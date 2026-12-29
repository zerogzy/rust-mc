//! 地形渲染：区段常驻显存 + GPU 两遍剔除（视锥 + Hi-Z 遮挡 + 朝向）+ 间接绘制。
//!
//! 每帧流程：
//!   上传新网格 → 第一遍剔除（上一帧可见的）→ 画第一遍 → 用深度建 Hi-Z
//!   → 第二遍剔除（全部视锥内的测 Hi-Z，新露出来的补画）→ 画第二遍
//! 剔除用的是这一帧的相机，所以转身当帧就能看到身后（身后的区段本来就常驻显存）。

use crate::context::Gpu;
use crate::mem::{Buffer, Image, Location, RangeAlloc, immediate};
use crate::textures::MAX_PARTS;
use ash::vk;
use glam::{IVec3, Mat4, Vec3, Vec4};
use std::collections::{HashMap, VecDeque};

pub const MAX_SLOTS: u32 = 196_608;
/// 每个区段的分桶数：6 个朝向 + 一直画的（斜面、镂空）+ 近处细节 + 远处替身。
pub const BUCKETS: usize = 9;
/// 每遍的绘制命令分几份（见 cull.wgsl）：前面的是实心面，从近到远；最后一份要挖洞。
const LISTS: u32 = 5;
/// 选了光影包时，远景的在第一遍的这一份里（cull.wgsl 的 FAR）。
const FAR: u64 = 3;
/// 每份最多多少条。
pub const MAX_DRAWS: u32 = 200_000;
/// 面缓冲容量：5600 万个面（448 MB）。视距 32 + 7 级远景要 4400 万。
pub const FACE_CAPACITY: u32 = 56 * 1024 * 1024;
const META_WORDS: u64 = 16;
const META_BYTES: u64 = META_WORDS * 4;
const STAGING_PER_FRAME: u64 = 32 * 1024 * 1024;
/// 两帧的 [`FrameUniform`] 隔多远：256 的倍数（设备要求的对齐最大是 256），要放得下一份。
const UNIFORM_STRIDE: u64 = 768;
const _: () = assert!(std::mem::size_of::<FrameUniform>() as u64 <= UNIFORM_STRIDE);
const COUNTERS: usize = 2 * LISTS as usize + 4;
const MAX_QUADS_PER_DRAW: u32 = 131_072;
/// 一帧最多画多少个半透明面、多少个区段。
const MAX_GLASS: u64 = 262_144;
const MAX_GLASS_DRAWS: u64 = 16384;
/// 气候颜色图的边长（点），每点 3 个数（草、树叶、水）。
const CLIMATE_SIZE: usize = 512;
/// 踩草图：128×128 个 u32。
pub const TREAD: usize = 128;
const TREAD_BYTES: u64 = (TREAD * TREAD * 4) as u64;
/// 8 级，每级 256×256 位。
const COVER_BYTES: u64 = 8 * 256 * 256 / 8;
const CLIMATE_BYTES: u64 = (CLIMATE_SIZE * CLIMATE_SIZE * 12) as u64;
/// 物体（船）：每帧一份变换，最多这么多个。区段元数据第 14 字 = 物体编号 + 1（0 = 地形），第 15 字 = 光照页 + 1。
pub const MAX_BODIES: usize = 8192;
const BODY_BYTES: u64 = 96;
/// 船舱光照页：每页 20³ 格、两格一个 u32（格式见 mods/physics_structures/phys 的 light.rs）。
pub const PAGE_WORDS: u64 = 4000;
pub const MAX_PAGES: u32 = 2048;
/// 干格子表（每格一个字节，四格一个 u32）的总容量（u32）。
const DRY_WORDS: u32 = 8 << 20;
/// 船灯和干格子的查找网格：相机周围 32×16×32 个 16³ 格。
pub const DYN_GRID: [i32; 3] = [32, 16, 32];
const DYN_CELLS: usize = 32 * 16 * 32;
const DYN_ENTRIES: usize = 65536;
pub const MAX_POINT_LIGHTS: usize = 4096;
/// 一帧的网格数据（u32）：头 4 + 每格 2 + 条目 + 灯（每个 4）。
const DYN_WORDS: usize = 4 + DYN_CELLS * 2 + DYN_ENTRIES + MAX_POINT_LIGHTS * 4;

/// 一个物体这一帧的样子：局部 → 相对相机的变换（rel = rot·p + pos，rot 按行存），世界里的包围盒（相对相机），干格子表。
#[derive(Clone, Copy, Debug, Default)]
pub struct BodyDraw {
    pub rot: [[f32; 3]; 3],
    pub pos: [f32; 3],
    pub aabb: ([f32; 3], [f32; 3]),
    pub dry: Option<DryDraw>,
}

/// 干格子表的参数：包围盒最小角（局部格）、尺寸，S = base + code × scale，level = 现在的水面（局部高度）。
#[derive(Clone, Copy, Debug)]
pub struct DryDraw {
    pub lo: [i32; 3],
    pub dim: [u32; 3],
    pub base: f32,
    pub scale: f32,
    pub level: f32,
}

pub const DEPTH_FORMAT: vk::Format = vk::Format::D32_SFLOAT;
/// G-buffer：反照率（sRGB，采样时自动转线性）和法线。
pub const ALBEDO_FORMAT: vk::Format = vk::Format::R8G8B8A8_SRGB;
pub const NORMAL_FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
/// G-buffer 第三张：r 天空光，g 方块光，b 环境光遮蔽（都已平滑），a = 1。
pub const LIGHT_FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;

/// 光影包画地形：收 (哪一部分、清不清深度、地形的描述符集、画)，自己开始渲染、绑管线，中间调用"画"。
pub type Swap<'a> = &'a dyn Fn(Part, bool, vk::DescriptorSet, &dyn Fn());

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    /// 远景，有自己的深度图，最先画
    Distant,
    Solid,
    Cutout,
    Glass,
}

/// 光影包怎么换掉地形的画法。
#[derive(Clone, Copy)]
pub struct Take<'a> {
    pub draw: Swap<'a>,
    /// 包的投影（OpenGL 的深度范围）：遮挡剔除要拿同样的深度比
    pub projection: Mat4,
}

/// 一个区段的网格（来自世界线程）。
pub struct TerrainMesh {
    /// (级, x, y, z)，只用来识别同一个区段。
    pub key: [i32; 4],
    /// 区段原点（格）。
    pub origin: [i32; 3],
    /// 水平缩放 log2 | 竖直缩放 log2 << 8 | 级 << 16；完整方块是 0。
    pub scale: u32,
    pub faces: Vec<u64>,
    pub counts: [u32; BUCKETS],
    /// 物体编号 + 1（0 = 地形）。
    pub body: u32,
    /// 船的区段：船舱光照页（PAGE_WORDS 个 u32）。
    pub light: Option<Vec<u32>>,
}

/// 草、树叶、水在一大片范围里的颜色（world/src/tint.rs 算的）。
pub struct ClimateMap {
    /// 左上角的方块坐标 (x, z)。
    pub origin: [i32; 2],
    /// 一个点多少格。
    pub texel: i32,
    /// 512×512 个点，sRGB 0xBBGGRR。
    pub colors: Vec<[u32; 3]>,
}

/// 一个区段里排好序的半透明面（从远到近）。
#[derive(Clone, Copy, Default)]
pub struct GlassSection {
    pub origin: [i32; 3],
    pub start: u32,
    pub count: u32,
    /// 物体编号 + 1（0 = 地形）；船的区段在 key 里找光照页。
    pub body: u32,
    pub key: [i32; 4],
}

/// 整格方块的一个面用什么贴图。flags 见 terrain.wgsl。
#[derive(Clone, Copy)]
pub struct Material {
    /// 贴图层；`u32::MAX` 表示没有贴图（只用颜色）。
    pub base: u32,
    pub overlay: u32,
    pub flags: u32,
    /// 线性空间的上色颜色。
    pub tint: [f32; 3],
}

/// 地形用到的贴图、材质表、四边形表。
#[derive(Default)]
pub struct TerrainAssets {
    /// 每层 16×16 RGBA8（sRGB），5 级 mip 连着放。
    pub layers: Vec<Vec<u8>>,
    /// 64×64 的大图。
    pub big: Vec<Vec<u8>>,
    pub materials: Vec<Material>,
    /// 四边形表的原始字节，每个 96 字节（terrain.wgsl 的 Quad）。
    pub quads: Vec<u8>,
}

/// 相机：整数方块坐标 + 小数部分，避免离原点远时精度丢失。
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub block: IVec3,
    pub frac: Vec3,
    /// 世界 → 视图的旋转（不含平移，含镜头晃动），视图空间朝 -Z 看。
    pub view: Mat4,
    pub fov_y: f32,
}

impl Camera {
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let proj = Mat4::perspective_infinite_reverse_rh(self.fov_y, aspect, 0.05);
        proj * self.view
    }
}

pub struct FrameInput {
    pub camera: Camera,
    /// 世界最低的方块高度：再往下当实心，不透光。
    pub min_y: i32,
    /// 冻结剔除用的相机（调试：看剔除效果）。冻结时不做遮挡剔除。
    pub cull_camera: Option<Camera>,
    pub occlusion: bool,
    pub sky: [f32; 3],
    /// 每一级负责的外半径（格）。
    pub lod_radii: [f32; 8],
    /// 最高级（0 表示没有远景）。
    pub lod_levels: u32,
    /// 哪一级的哪块能画（world::lod::LodStreamer::cover）和版本号。
    pub cover: (std::sync::Arc<Vec<u32>>, u64),
    /// 有的地方该画的那级还没到，要查 cover。
    pub gaps: bool,
    /// 平滑光照；关掉时每个面一个亮度，没有环境光遮蔽。
    pub smooth_lighting: bool,
    /// 实体顶点（相对相机）。
    pub entities: Vec<crate::entity::EntityVertex>,
    /// 动物。
    pub mobs: crate::mobs::MobFrame,
    /// 骨骼模型（模组画的、物品边框里的）和它们的特效。
    pub models: crate::models::ModelFrame,
    /// 第一人称手的投影矩阵（手的顶点在相机空间里给出时用；原版画手用固定 70° 视野）。
    pub hand_proj: glam::Mat4,
    /// 这一帧要不要阴影贴图（光影模块决定）。
    pub shadow: Option<crate::shadow::ShadowRequest>,
    /// 只投影子、不画出来的顶点（第一人称时自己的身体），和 entities 一起进阴影贴图。
    pub shadow_entities: Vec<crate::entity::EntityVertex>,
    /// 时间抗锯齿的画面抖动（NDC，(0,0) = 不抖）。
    pub jitter: [f32; 2],
    /// 正在挖的方块（世界坐标）和裂纹贴图层，自己的在前；多过 [`MAX_CRACKS`] 的不画。
    pub cracks: Vec<([i32; 3], u32)>,
    /// 选中框的棱（相对相机的两个端点）。
    pub outline: Vec<[[f32; 3]; 2]>,
    /// 半透明方块的面，区段从远到近、面也从远到近。
    pub glass_faces: std::sync::Arc<Vec<u64>>,
    pub glass_sections: Vec<GlassSection>,
    /// glass_faces 的版本：和这一格缓冲上次写的一样就不重传
    pub glass_gen: u64,
    /// 半透明的实体顶点（手里、地上的玻璃）。
    pub glass_entities: Vec<crate::entity::EntityVertex>,
    /// 草叶的风：(秒, 强度)。
    pub wind: [f32; 2],
    /// 草被踩成什么样（terrain.wgsl 的 tread），128×128；空 = 没人踩。
    pub tread: Vec<u32>,
    /// 气候颜色图；None = 全用平原的颜色。
    pub climate: Option<std::sync::Arc<ClimateMap>>,
    /// 要换内容的贴图层（动画）：(层, 5 级 mip)。
    pub texture_updates: Vec<(u32, Vec<u8>)>,
    /// 物体（船）：下标 k 对应元数据里的物体编号 k + 1。
    pub bodies: Vec<BodyDraw>,
    /// 要换的干格子表：(物体下标, 每格一个字节；None = 删掉)。
    pub dry_uploads: Vec<(u32, Option<std::sync::Arc<Vec<u8>>>)>,
    /// 船灯（世界方块坐标 + 亮度），照原版方块光：亮度 − 曼哈顿距离。
    pub point_lights: Vec<[i32; 4]>,
}

impl ClimateMap {
    /// (x, z) 处某一种（0 草 1 树叶 2 水）的颜色，sRGB 0..1。图外面没有。
    pub fn at(&self, kind: usize, x: f64, z: f64) -> Option<[f32; 3]> {
        let i = |v: f64, o: i32| (v as i32 - o).div_euclid(self.texel);
        let (a, b) = (i(x, self.origin[0]), i(z, self.origin[1]));
        let c = (0..512).contains(&a).then(|| self.colors.get((b * 512 + a) as usize)).flatten()?[kind];
        Some([0, 8, 16].map(|s| (c >> s & 255) as f32 / 255.0))
    }
}

impl FrameInput {
    pub fn has_glass(&self) -> bool {
        !self.glass_sections.is_empty() || !self.glass_entities.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TerrainStats {
    pub draws_phase1: u32,
    pub draws_phase2: u32,
    pub faces_phase1: u32,
    pub faces_phase2: u32,
    pub in_frustum: u32,
    pub occluded: u32,
    pub resident_sections: u32,
    pub resident_faces: u64,
}

/// 同时画几处裂纹，和 terrain.wgsl、cull.wgsl 里数组的长度一样。
pub const MAX_CRACKS: usize = 8;

#[repr(C)]
#[derive(Clone, Copy)]
struct FrameUniform {
    view_proj: [f32; 16],
    cull_view_proj: [f32; 16],
    planes: [[f32; 4]; 6],
    cam_block: [i32; 4],
    cam_frac: [f32; 4],
    cull_block: [i32; 4],
    cull_frac: [f32; 4],
    hiz_size: [f32; 4],
    params: [u32; 4],
    sky: [f32; 4],
    radii: [[f32; 4]; 2],
    cracks: [[i32; 4]; MAX_CRACKS],
    climate: [i32; 4],
    wind: [f32; 4],
}

struct Slot {
    index: u32,
    face_off: u32,
    face_count: u32,
    page: Option<u32>,
}

enum Deferred {
    Faces(u32, u32),
    Slot(u32),
    Page(u32),
    Dry(u32, u32),
}

struct SizeDependent {
    depth: Image,
    hiz: Image,
    pool: vk::DescriptorPool,
    hiz_sets: Vec<vk::DescriptorSet>,
}

pub struct Terrain {
    faces: Buffer,
    metas: Buffer,
    draws: Buffer,
    counters: Buffer,
    visible: Buffer,
    index: Buffer,
    staging: Buffer,
    readback: Buffer,
    uniforms: Buffer,
    materials: Buffer,
    quads: Buffer,
    textures: crate::textures::TextureArray,
    big: crate::textures::TextureArray,
    glass_faces: Buffer,
    /// 两格缓冲里各写的是第几版半透明面
    glass_written: [std::sync::atomic::AtomicU64; 2],
    glass_metas: Buffer,
    climate: Buffer,
    tread: Buffer,
    cover: Buffer,
    cover_version: u64,
    /// 这一帧的那份里还有没清掉的脚印。
    trodden: [bool; 2],
    /// 显卡里现在是哪一张。
    climate_map: Option<std::sync::Arc<ClimateMap>>,
    light: crate::lightvol::LightVolume,
    /// 物体变换（每帧一半）、船舱光照页、干格子表、船灯和干格子的查找网格（每帧一半）。
    bodies: Buffer,
    pages: Buffer,
    free_pages: Vec<u32>,
    dry: Buffer,
    dry_alloc: RangeAlloc,
    /// 物体下标 → 干格子表在 dry 里的 (起点, 长度)（u32）。
    dry_slots: HashMap<u32, (u32, u32)>,
    dyn_grid: Buffer,
    alloc: RangeAlloc,
    slots: HashMap<[i32; 4], Slot>,
    free_slots: Vec<u32>,
    slot_high: u32,
    deferred: VecDeque<(u64, Deferred)>,
    frame_no: u64,

    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    sets: [vk::DescriptorSet; 2],
    glass_sets: [vk::DescriptorSet; 2],
    layout: vk::PipelineLayout,
    cull1: vk::Pipeline,
    cull2: vk::Pipeline,
    draw: vk::Pipeline,
    draw_solid: vk::Pipeline,
    draw_glass: vk::Pipeline,
    hiz_set_layout: vk::DescriptorSetLayout,
    hiz_layout: vk::PipelineLayout,
    hiz_first: vk::Pipeline,
    hiz_reduce: vk::Pipeline,
    size: Option<SizeDependent>,
    /// 每种材质当模组流体用时流动贴图的第一层；不是流体的是没有意义的数
    fluid_layers: Vec<u32>,
    /// 深度图另加的用途：光影包要把深度抄出来
    pub extra_depth_usage: vk::ImageUsageFlags,
    pub stats: TerrainStats,
    /// 下一帧先把整个世界清空（退出世界、换世界）。
    clear: bool,
    /// 下一帧先删掉全部网格，光照留着（换资源包）。
    clear_meshes: bool,
    /// 方块贴图最远用到第几级 mip（设置里的）。
    mip_levels: u32,
}

fn spirv(bytes: &[u8]) -> Vec<u32> {
    ash::util::read_spv(&mut std::io::Cursor::new(bytes)).expect("SPIR-V 格式错误")
}

macro_rules! shader {
    ($name:literal) => {
        spirv(include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".spv")))
    };
}

/// 跟着方块外观走的那几样：换资源包时整个换掉。
struct Surfaces {
    materials: Buffer,
    quads: Buffer,
    textures: crate::textures::TextureArray,
    big: crate::textures::TextureArray,
    fluid_layers: Vec<u32>,
}

impl Surfaces {
    /// `staging` 至少有 STAGING_PER_FRAME × 2 字节，而且显卡没在用。
    fn new(gpu: &Gpu, staging: &Buffer, assets: &TerrainAssets) -> Result<Self, vk::Result> {
        use vk::BufferUsageFlags as U;
        let mat_bytes: Vec<u8> = assets
            .materials
            .iter()
            .flat_map(|m| {
                let mut b = Vec::with_capacity(32);
                for w in [m.base, m.overlay, m.flags, 0] {
                    b.extend_from_slice(&w.to_le_bytes());
                }
                for f in [m.tint[0], m.tint[1], m.tint[2], 1.0] {
                    b.extend_from_slice(&f.to_le_bytes());
                }
                b
            })
            .collect();
        // 表可能比暂存缓冲大（原版加模组的模型），按暂存缓冲的大小分块传；immediate 等传完才返回，暂存缓冲可以接着用
        let filled = |bytes: &[u8], least: u64| -> Result<Buffer, vk::Result> {
            let buffer = Buffer::new(gpu, (bytes.len() as u64).max(least), U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
            for (k, chunk) in bytes.chunks((STAGING_PER_FRAME * 2) as usize).enumerate() {
                staging.write(0, chunk);
                let dst_offset = k as u64 * STAGING_PER_FRAME * 2;
                immediate(gpu, |cmd| unsafe {
                    gpu.device.cmd_copy_buffer(cmd, staging.handle, buffer.handle, &[vk::BufferCopy { src_offset: 0, dst_offset, size: chunk.len() as u64 }]);
                })?;
            }
            Ok(buffer)
        };
        Ok(Self {
            materials: filled(&mat_bytes, 32)?,
            quads: filled(&assets.quads, 96)?,
            textures: crate::textures::TextureArray::new(gpu, 16, 5, &assets.layers)?,
            big: crate::textures::TextureArray::new(gpu, 64, 1, &assets.big)?,
            // 高两位是标志，有的话不是层号
            fluid_layers: assets.materials.iter().take(255).map(|m| if m.flags >> 30 == 0 { m.flags } else { u32::MAX }).collect(),
        })
    }
}

impl Terrain {
    pub fn new(gpu: &Gpu, assets: &TerrainAssets) -> Result<Self, vk::Result> {
        use vk::BufferUsageFlags as U;
        let faces = Buffer::new(gpu, FACE_CAPACITY as u64 * 8, U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let metas = Buffer::new(gpu, MAX_SLOTS as u64 * META_BYTES, U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let draws = Buffer::new(gpu, MAX_DRAWS as u64 * 2 * LISTS as u64 * 20, U::STORAGE_BUFFER | U::INDIRECT_BUFFER, Location::Device)?;
        let counters = Buffer::new(gpu, COUNTERS as u64 * 4, U::STORAGE_BUFFER | U::INDIRECT_BUFFER | U::TRANSFER_DST | U::TRANSFER_SRC, Location::Device)?;
        let visible = Buffer::new(gpu, MAX_SLOTS as u64 * 4, U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let index = Buffer::new(gpu, MAX_QUADS_PER_DRAW as u64 * 6 * 4, U::INDEX_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let staging = Buffer::new(gpu, STAGING_PER_FRAME * 2, U::TRANSFER_SRC, Location::Upload)?;
        let readback = Buffer::new(gpu, COUNTERS as u64 * 4 * 2, U::TRANSFER_DST, Location::Readback)?;
        let uniforms = Buffer::new(gpu, UNIFORM_STRIDE * 2, U::UNIFORM_BUFFER, Location::Upload)?;
        let Surfaces { materials, quads, textures, big, fluid_layers } = Surfaces::new(gpu, &staging, assets)?;
        let glass_faces = Buffer::new(gpu, MAX_GLASS * 8 * 2, U::STORAGE_BUFFER, Location::Upload)?;
        let glass_metas = Buffer::new(gpu, MAX_GLASS_DRAWS * META_BYTES * 2, U::STORAGE_BUFFER, Location::Upload)?;
        let climate = Buffer::new(gpu, CLIMATE_BYTES, U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let tread = Buffer::new(gpu, TREAD_BYTES * 2, U::STORAGE_BUFFER, Location::Upload)?;
        tread.write(0, &vec![0u8; TREAD_BYTES as usize * 2]);
        let cover = Buffer::new(gpu, COVER_BYTES, U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let light = crate::lightvol::LightVolume::new(gpu)?;
        let bodies = Buffer::new(gpu, MAX_BODIES as u64 * BODY_BYTES * 2, U::STORAGE_BUFFER, Location::Upload)?;
        let pages = Buffer::new(gpu, MAX_PAGES as u64 * PAGE_WORDS * 4, U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let dry = Buffer::new(gpu, DRY_WORDS as u64 * 4, U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let dyn_grid = Buffer::new(gpu, DYN_WORDS as u64 * 4 * 2, U::STORAGE_BUFFER, Location::Upload)?;
        dyn_grid.write(0, &vec![0u8; DYN_WORDS * 4 * 2]);
        bodies.write(0, &vec![0u8; (MAX_BODIES as u64 * BODY_BYTES * 2) as usize]);

        // 四边形索引 0,1,2,2,3,0（每个面 4 个顶点）。
        let idx: Vec<u32> = (0..MAX_QUADS_PER_DRAW).flat_map(|q| [0, 1, 2, 2, 3, 0].map(|i| q * 4 + i)).collect();
        let idx_bytes: Vec<u8> = idx.iter().flat_map(|v| v.to_le_bytes()).collect();
        staging.write(0, &idx_bytes);
        immediate(gpu, |cmd| unsafe {
            gpu.device.cmd_copy_buffer(cmd, staging.handle, index.handle, &[vk::BufferCopy { src_offset: 0, dst_offset: 0, size: idx_bytes.len() as u64 }]);
            gpu.device.cmd_fill_buffer(cmd, visible.handle, 0, vk::WHOLE_SIZE, 0);
            gpu.device.cmd_fill_buffer(cmd, metas.handle, 0, vk::WHOLE_SIZE, 0);
            gpu.device.cmd_fill_buffer(cmd, cover.handle, 0, vk::WHOLE_SIZE, 0);
        })?;

        unsafe {
            let dev = &gpu.device;
            let b = |binding: u32, ty: vk::DescriptorType| {
                vk::DescriptorSetLayoutBinding::default().binding(binding).descriptor_type(ty).descriptor_count(1).stage_flags(vk::ShaderStageFlags::ALL)
            };
            let bindings = [
                b(0, vk::DescriptorType::UNIFORM_BUFFER),
                b(1, vk::DescriptorType::STORAGE_BUFFER),
                b(2, vk::DescriptorType::STORAGE_BUFFER),
                b(3, vk::DescriptorType::STORAGE_BUFFER),
                b(4, vk::DescriptorType::STORAGE_BUFFER),
                b(5, vk::DescriptorType::STORAGE_BUFFER),
                b(6, vk::DescriptorType::SAMPLED_IMAGE),
                b(7, vk::DescriptorType::STORAGE_BUFFER),
                b(8, vk::DescriptorType::SAMPLED_IMAGE),
                b(9, vk::DescriptorType::SAMPLER),
                b(10, vk::DescriptorType::SAMPLED_IMAGE),
                b(11, vk::DescriptorType::STORAGE_BUFFER),
                b(12, vk::DescriptorType::STORAGE_BUFFER),
                b(13, vk::DescriptorType::SAMPLED_IMAGE),
                b(14, vk::DescriptorType::SAMPLED_IMAGE),
                b(15, vk::DescriptorType::STORAGE_BUFFER),
                b(16, vk::DescriptorType::STORAGE_BUFFER),
                b(17, vk::DescriptorType::STORAGE_BUFFER),
                b(18, vk::DescriptorType::SAMPLED_IMAGE),
                b(19, vk::DescriptorType::STORAGE_BUFFER),
                b(20, vk::DescriptorType::STORAGE_BUFFER),
                b(21, vk::DescriptorType::STORAGE_BUFFER),
                b(22, vk::DescriptorType::STORAGE_BUFFER),
                b(23, vk::DescriptorType::SAMPLED_IMAGE),
                b(24, vk::DescriptorType::SAMPLED_IMAGE),
            ];
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let pool = dev.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default().max_sets(4).pool_sizes(&[
                    vk::DescriptorPoolSize { ty: vk::DescriptorType::UNIFORM_BUFFER, descriptor_count: 4 },
                    vk::DescriptorPoolSize { ty: vk::DescriptorType::STORAGE_BUFFER, descriptor_count: 96 },
                    vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLED_IMAGE, descriptor_count: 32 },
                    vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLER, descriptor_count: 4 },
                ]),
                None,
            )?;
            let layouts = [set_layout; 4];
            let s = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&layouts))?;
            let sets = [s[0], s[1]];
            // 半透明的：除了面和区段表换成每帧现写的，其他一样。
            let glass_sets = [s[2], s[3]];
            for (k, &set) in s.iter().enumerate() {
                let (i, glass) = (k % 2, k >= 2);
                let ub = [vk::DescriptorBufferInfo { buffer: uniforms.handle, offset: i as u64 * UNIFORM_STRIDE, range: UNIFORM_STRIDE }];
                let sb = |buf: &Buffer| [vk::DescriptorBufferInfo { buffer: buf.handle, offset: 0, range: vk::WHOLE_SIZE }];
                let part = |buf: &Buffer, range: u64| [vk::DescriptorBufferInfo { buffer: buf.handle, offset: i as u64 * range, range }];
                let f = if glass { part(&glass_faces, MAX_GLASS * 8) } else { sb(&faces) };
                let m = if glass { part(&glass_metas, MAX_GLASS_DRAWS * META_BYTES) } else { sb(&metas) };
                let (d, c, v, mt, qd) = (sb(&draws), sb(&counters), sb(&visible), sb(&materials), sb(&quads));
                let bi = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: big.views[0], image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
                let [ti, t2, t3, t4] =
                    textures.views.map(|v| [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: v, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }]);
                let si = [vk::DescriptorImageInfo { sampler: textures.sampler, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
                let lv = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: light.view, image_layout: vk::ImageLayout::GENERAL }];
                let lo = sb(&light.owner);
                let cl = sb(&climate);
                let tr = part(&tread, TREAD_BYTES);
                let cv = sb(&cover);
                let (bd, pg, dg, dr) = (sb(&bodies), sb(&pages), sb(&dyn_grid), sb(&dry));
                let w = |binding: u32, ty: vk::DescriptorType| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(binding).descriptor_type(ty);
                dev.update_descriptor_sets(
                    &[
                        w(0, vk::DescriptorType::UNIFORM_BUFFER).buffer_info(&ub),
                        w(1, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&f),
                        w(2, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&m),
                        w(3, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&d),
                        w(4, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&c),
                        w(5, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&v),
                        w(7, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&mt),
                        w(8, vk::DescriptorType::SAMPLED_IMAGE).image_info(&ti),
                        w(18, vk::DescriptorType::SAMPLED_IMAGE).image_info(&t2),
                        w(23, vk::DescriptorType::SAMPLED_IMAGE).image_info(&t3),
                        w(24, vk::DescriptorType::SAMPLED_IMAGE).image_info(&t4),
                        w(9, vk::DescriptorType::SAMPLER).image_info(&si),
                        w(10, vk::DescriptorType::SAMPLED_IMAGE).image_info(&lv),
                        w(11, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&lo),
                        w(12, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&qd),
                        w(13, vk::DescriptorType::SAMPLED_IMAGE).image_info(&bi),
                        w(15, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&cl),
                        w(16, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&tr),
                        w(17, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&cv),
                        w(19, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&bd),
                        w(20, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&pg),
                        w(21, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&dg),
                        w(22, vk::DescriptorType::STORAGE_BUFFER).buffer_info(&dr),
                    ],
                    &[],
                );
            }
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]), None)?;

            let cull_code = shader!("cull");
            let cull_mod = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&cull_code), None)?;
            let cull1 = compute_pipeline(dev, layout, cull_mod, c"cs_phase1")?;
            let cull2 = compute_pipeline(dev, layout, cull_mod, c"cs_phase2")?;
            dev.destroy_shader_module(cull_mod, None);

            let draw = draw_pipeline(dev, layout, c"fs_main")?;
            let draw_solid = draw_pipeline(dev, layout, c"fs_solid")?;
            let draw_glass = draw_pipeline(dev, layout, c"fs_glass")?;

            let hb = [b(0, vk::DescriptorType::SAMPLED_IMAGE), b(1, vk::DescriptorType::STORAGE_IMAGE)];
            let hiz_set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&hb), None)?;
            let hiz_layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[hiz_set_layout]), None)?;
            let first_code = shader!("hiz_first");
            let m1 = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&first_code), None)?;
            let hiz_first = compute_pipeline(dev, hiz_layout, m1, c"main")?;
            dev.destroy_shader_module(m1, None);
            let reduce_code = shader!("hiz_reduce");
            let m2 = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&reduce_code), None)?;
            let hiz_reduce = compute_pipeline(dev, hiz_layout, m2, c"main")?;
            dev.destroy_shader_module(m2, None);

            Ok(Self {
                faces,
                metas,
                draws,
                counters,
                visible,
                index,
                staging,
                readback,
                uniforms,
                materials,
                quads,
                textures,
                big,
                glass_faces,
                glass_written: [const { std::sync::atomic::AtomicU64::new(u64::MAX) }; 2],
                glass_metas,
                climate,
                tread,
                cover,
                cover_version: 0,
                trodden: [false; 2],
                climate_map: None,
                light,
                bodies,
                pages,
                free_pages: (0..MAX_PAGES).rev().collect(),
                dry,
                dry_alloc: RangeAlloc::new(DRY_WORDS),
                dry_slots: HashMap::new(),
                dyn_grid,
                alloc: RangeAlloc::new(FACE_CAPACITY),
                slots: HashMap::new(),
                free_slots: Vec::new(),
                slot_high: 0,
                deferred: VecDeque::new(),
                frame_no: 0,
                set_layout,
                pool,
                sets,
                glass_sets,
                layout,
                cull1,
                cull2,
                draw,
                draw_solid,
                draw_glass,
                hiz_set_layout,
                hiz_layout,
                hiz_first,
                hiz_reduce,
                size: None,
                fluid_layers,
                extra_depth_usage: vk::ImageUsageFlags::empty(),
                stats: TerrainStats::default(),
                clear: false,
                clear_meshes: false,
                mip_levels: u32::MAX,
            })
        }
    }

    /// 方块贴图最远用到第几级 mip，换资源包以后也照它。调用前 GPU 必须空闲。
    pub fn set_mip_levels(&mut self, gpu: &Gpu, levels: u32) -> Result<(), vk::Result> {
        self.textures.limit_mips(gpu, levels)?;
        self.mip_levels = levels;
        let si = [vk::DescriptorImageInfo { sampler: self.textures.sampler, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
        for set in self.sets.into_iter().chain(self.glass_sets) {
            let w = vk::WriteDescriptorSet::default().dst_set(set).dst_binding(9).descriptor_type(vk::DescriptorType::SAMPLER).image_info(&si);
            unsafe { gpu.device.update_descriptor_sets(&[w], &[]) };
        }
        Ok(())
    }

    /// 换资源包：换掉贴图、材质、四边形，删掉全部网格（里面记的是旧编号），光照留着。调用前 GPU 必须空闲。
    pub fn set_assets(&mut self, gpu: &Gpu, assets: &TerrainAssets) -> Result<(), vk::Result> {
        let mut new = Surfaces::new(gpu, &self.staging, assets)?;
        new.textures.limit_mips(gpu, self.mip_levels)?;
        let old = Surfaces {
            materials: std::mem::replace(&mut self.materials, new.materials),
            quads: std::mem::replace(&mut self.quads, new.quads),
            textures: std::mem::replace(&mut self.textures, new.textures),
            big: std::mem::replace(&mut self.big, new.big),
            fluid_layers: std::mem::replace(&mut self.fluid_layers, new.fluid_layers),
        };
        old.materials.destroy(gpu);
        old.quads.destroy(gpu);
        old.textures.destroy(gpu);
        old.big.destroy(gpu);
        use vk::DescriptorType as T;
        let sb = |buf: &Buffer| [vk::DescriptorBufferInfo { buffer: buf.handle, offset: 0, range: vk::WHOLE_SIZE }];
        let im = |view: vk::ImageView| [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
        let (mt, qd, bi) = (sb(&self.materials), sb(&self.quads), im(self.big.views[0]));
        let [t1, t2, t3, t4] = self.textures.views.map(im);
        let si = [vk::DescriptorImageInfo { sampler: self.textures.sampler, image_view: vk::ImageView::null(), image_layout: vk::ImageLayout::UNDEFINED }];
        for set in self.sets.into_iter().chain(self.glass_sets) {
            let w = |binding: u32, ty: T| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(binding).descriptor_type(ty);
            unsafe {
                gpu.device.update_descriptor_sets(
                    &[
                        w(7, T::STORAGE_BUFFER).buffer_info(&mt),
                        w(8, T::SAMPLED_IMAGE).image_info(&t1),
                        w(18, T::SAMPLED_IMAGE).image_info(&t2),
                        w(23, T::SAMPLED_IMAGE).image_info(&t3),
                        w(24, T::SAMPLED_IMAGE).image_info(&t4),
                        w(9, T::SAMPLER).image_info(&si),
                        w(12, T::STORAGE_BUFFER).buffer_info(&qd),
                        w(13, T::SAMPLED_IMAGE).image_info(&bi),
                    ],
                    &[],
                );
            }
        }
        self.clear_meshes = true;
        Ok(())
    }

    /// 窗口尺寸变化后重建深度图和 Hi-Z（调用前 GPU 必须空闲）。
    pub fn resize(&mut self, gpu: &Gpu, extent: vk::Extent2D) -> Result<(), vk::Result> {
        if let Some(old) = self.size.take() {
            old.depth.destroy(gpu);
            old.hiz.destroy(gpu);
            unsafe { gpu.device.destroy_descriptor_pool(old.pool, None) };
        }
        let depth = Image::new(
            gpu,
            extent,
            DEPTH_FORMAT,
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED | self.extra_depth_usage,
            vk::ImageAspectFlags::DEPTH,
            1,
        )?;
        let hiz_extent = vk::Extent2D { width: (extent.width / 2).max(1), height: (extent.height / 2).max(1) };
        let mips = 32 - hiz_extent.width.max(hiz_extent.height).leading_zeros();
        let hiz = Image::new(
            gpu,
            hiz_extent,
            vk::Format::R32_SFLOAT,
            vk::ImageUsageFlags::STORAGE | vk::ImageUsageFlags::SAMPLED,
            vk::ImageAspectFlags::COLOR,
            mips.max(2),
        )?;
        immediate(gpu, |cmd| unsafe {
            let b = [vk::ImageMemoryBarrier2::default()
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::GENERAL)
                .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)
                .image(hiz.handle)
                .subresource_range(
                    vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(vk::REMAINING_MIP_LEVELS).layer_count(1),
                )];
            gpu.device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
        })?;

        unsafe {
            let dev = &gpu.device;
            let n = hiz.mips;
            let pool = dev.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default().max_sets(n).pool_sizes(&[
                    vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLED_IMAGE, descriptor_count: n },
                    vk::DescriptorPoolSize { ty: vk::DescriptorType::STORAGE_IMAGE, descriptor_count: n },
                ]),
                None,
            )?;
            let layouts = vec![self.hiz_set_layout; n as usize];
            let hiz_sets = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&layouts))?;
            for (m, &set) in hiz_sets.iter().enumerate() {
                let src = if m == 0 {
                    [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: depth.view, image_layout: vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL }]
                } else {
                    [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: hiz.mip_views[m - 1], image_layout: vk::ImageLayout::GENERAL }]
                };
                let dst = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: hiz.mip_views[m], image_layout: vk::ImageLayout::GENERAL }];
                dev.update_descriptor_sets(
                    &[
                        vk::WriteDescriptorSet::default().dst_set(set).dst_binding(0).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&src),
                        vk::WriteDescriptorSet::default().dst_set(set).dst_binding(1).descriptor_type(vk::DescriptorType::STORAGE_IMAGE).image_info(&dst),
                    ],
                    &[],
                );
            }
            // 剔除描述符集里的 Hi-Z（全部 mip）。
            for &set in &self.sets {
                let info = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: hiz.view, image_layout: vk::ImageLayout::GENERAL }];
                dev.update_descriptor_sets(
                    &[vk::WriteDescriptorSet::default().dst_set(set).dst_binding(6).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&info)],
                    &[],
                );
            }
            for &set in &self.glass_sets {
                let info = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: depth.view, image_layout: vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL }];
                dev.update_descriptor_sets(
                    &[vk::WriteDescriptorSet::default().dst_set(set).dst_binding(14).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&info)],
                    &[],
                );
            }
            self.size = Some(SizeDependent { depth, hiz, pool, hiz_sets });
        }
        Ok(())
    }

    /// 把上一轮这组资源的统计读回来（在等完这组的 fence 之后调用）。
    pub fn read_stats(&mut self, frame: usize, written: bool) {
        if written {
            let c: [u32; COUNTERS] = self.readback.read(frame as u64 * COUNTERS as u64 * 4);
            let n = LISTS as usize;
            self.stats.draws_phase1 = c[..n].iter().sum();
            self.stats.draws_phase2 = c[n..n * 2].iter().sum();
            [self.stats.faces_phase1, self.stats.faces_phase2, self.stats.in_frustum, self.stats.occluded] = std::array::from_fn(|i| c[n * 2 + i]);
        }
        self.stats.resident_sections = self.slots.len() as u32;
        self.stats.resident_faces = self.alloc.used;
    }

    fn take_slot(&mut self) -> Option<u32> {
        if let Some(s) = self.free_slots.pop() {
            return Some(s);
        }
        if self.slot_high < MAX_SLOTS {
            self.slot_high += 1;
            return Some(self.slot_high - 1);
        }
        None
    }

    /// 换世界：下一次 record_uploads 时删掉全部区段和光照。
    pub fn clear_world(&mut self) {
        self.clear = true;
    }

    /// 录制上传命令。删除全部处理；网格按顺序上传直到本帧暂存区用完，没传完的留在队列里下帧继续。
    pub fn record_uploads(
        &mut self,
        dev: &ash::Device,
        cmd: vk::CommandBuffer,
        frame: usize,
        removals: &mut Vec<[i32; 4]>,
        meshes: &mut VecDeque<TerrainMesh>,
        lights: &mut VecDeque<crate::lightvol::LightColumn>,
        texture_updates: &[(u32, Vec<u8>)],
        climate: Option<&std::sync::Arc<ClimateMap>>,
        cover: Option<&(std::sync::Arc<Vec<u32>>, u64)>,
        input: Option<&FrameInput>,
    ) {
        profile::zone!("terrain_uploads");
        self.frame_no += 1;
        // 回收已经确定不再被 GPU 使用的空间（晚 3 帧）。
        while let Some((when, _)) = self.deferred.front() {
            if *when > self.frame_no {
                break;
            }
            match self.deferred.pop_front().unwrap().1 {
                Deferred::Faces(off, len) => self.alloc.free(off, len),
                Deferred::Slot(s) => self.free_slots.push(s),
                Deferred::Page(p) => self.free_pages.push(p),
                Deferred::Dry(off, len) => self.dry_alloc.free(off, len),
            }
        }
        let later = self.frame_no + 3;
        let everything = std::mem::take(&mut self.clear);
        if std::mem::take(&mut self.clear_meshes) || everything {
            for (_, s) in self.slots.drain() {
                self.deferred.push_back((later, Deferred::Faces(s.face_off, s.face_count)));
                self.deferred.push_back((later, Deferred::Slot(s.index)));
                if let Some(p) = s.page {
                    self.deferred.push_back((later, Deferred::Page(p)));
                }
            }
            for (_, (off, len)) in self.dry_slots.drain() {
                self.deferred.push_back((later, Deferred::Dry(off, len)));
            }
            unsafe {
                dev.cmd_fill_buffer(cmd, self.metas.handle, 0, vk::WHOLE_SIZE, 0);
                if everything {
                    dev.cmd_fill_buffer(cmd, self.light.owner.handle, 0, vk::WHOLE_SIZE, crate::lightvol::NO_OWNER);
                }
                let b = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                    .dst_access_mask(vk::AccessFlags2::MEMORY_WRITE | vk::AccessFlags2::MEMORY_READ)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b));
            }
        }

        let base = frame as u64 * STAGING_PER_FRAME;
        let mut cursor = self.textures.record_update(dev, cmd, &self.staging, base, texture_updates);
        let same = match (climate, &self.climate_map) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            if let Some(c) = climate {
                cursor = cursor.div_ceil(16) * 16;
                let bytes: &[u8] = unsafe { std::slice::from_raw_parts(c.colors.as_ptr().cast(), std::mem::size_of_val(&c.colors[..])) };
                assert_eq!(bytes.len() as u64, CLIMATE_BYTES);
                self.staging.write(base + cursor, bytes);
                unsafe {
                    memory_barrier(dev, cmd, vk::PipelineStageFlags2::ALL_COMMANDS, vk::PipelineStageFlags2::ALL_COMMANDS);
                    dev.cmd_copy_buffer(cmd, self.staging.handle, self.climate.handle, &[vk::BufferCopy { src_offset: base + cursor, dst_offset: 0, size: CLIMATE_BYTES }]);
                }
                cursor += CLIMATE_BYTES;
            }
            self.climate_map = climate.cloned();
        }
        if let Some((bits, version)) = cover
            && *version != self.cover_version
        {
            self.cover_version = *version;
            cursor = cursor.div_ceil(16) * 16;
            let bytes: &[u8] = unsafe { std::slice::from_raw_parts(bits.as_ptr().cast(), std::mem::size_of_val(&bits[..])) };
            assert_eq!(bytes.len() as u64, COVER_BYTES);
            self.staging.write(base + cursor, bytes);
            unsafe {
                memory_barrier(dev, cmd, vk::PipelineStageFlags2::ALL_COMMANDS, vk::PipelineStageFlags2::ALL_COMMANDS);
                dev.cmd_copy_buffer(cmd, self.staging.handle, self.cover.handle, &[vk::BufferCopy { src_offset: base + cursor, dst_offset: 0, size: COVER_BYTES }]);
            }
            cursor += COVER_BYTES;
        }
        let mut face_copies = Vec::new();
        let mut meta_copies = Vec::new();
        let zero = [0u8; META_BYTES as usize];

        for key in removals.drain(..) {
            if let Some(s) = self.slots.remove(&key) {
                self.staging.write(base + cursor, &zero);
                meta_copies.push(vk::BufferCopy { src_offset: base + cursor, dst_offset: s.index as u64 * META_BYTES, size: META_BYTES });
                cursor += META_BYTES;
                self.deferred.push_back((later, Deferred::Faces(s.face_off, s.face_count)));
                self.deferred.push_back((later, Deferred::Slot(s.index)));
                if let Some(p) = s.page {
                    self.deferred.push_back((later, Deferred::Page(p)));
                }
            }
        }

        let mut page_copies = Vec::new();
        while let Some(m) = meshes.front() {
            let bytes = m.faces.len() as u64 * 8;
            let light_bytes = m.light.as_ref().map_or(0, |_| PAGE_WORDS * 4);
            if cursor + bytes + META_BYTES + light_bytes > STAGING_PER_FRAME {
                break;
            }
            let m = meshes.pop_front().unwrap();
            let count = m.faces.len() as u32;
            let Some(face_off) = self.alloc.alloc(count) else {
                eprintln!("面缓冲已满，丢弃区段 {:?}", m.key);
                continue;
            };
            // 同一位置已有旧网格：沿用槽位，旧的面空间延后释放。
            let mut old_page = None;
            let index = match self.slots.remove(&m.key) {
                Some(old) => {
                    self.deferred.push_back((later, Deferred::Faces(old.face_off, old.face_count)));
                    old_page = old.page;
                    old.index
                }
                None => match self.take_slot() {
                    Some(i) => i,
                    None => {
                        self.alloc.free(face_off, count);
                        eprintln!("区段槽位已满，丢弃区段 {:?}", m.key);
                        continue;
                    }
                },
            };
            let face_bytes: &[u8] = unsafe { std::slice::from_raw_parts(m.faces.as_ptr().cast(), bytes as usize) };
            self.staging.write(base + cursor, face_bytes);
            face_copies.push(vk::BufferCopy { src_offset: base + cursor, dst_offset: face_off as u64 * 8, size: bytes });
            cursor += bytes;

            let mut meta = [0u32; META_WORDS as usize];
            meta[0] = m.origin[0] as u32;
            meta[1] = m.origin[1] as u32;
            meta[2] = m.origin[2] as u32;
            meta[3] = face_off;
            meta[4..4 + BUCKETS].copy_from_slice(&m.counts);
            meta[13] = m.scale;
            meta[14] = m.body;
            // 光照页：旧的延后释放，换一页新的（GPU 可能还在读旧页）。页用完了就当露天。
            if let Some(p) = old_page {
                self.deferred.push_back((later, Deferred::Page(p)));
            }
            let page = m.light.as_ref().filter(|l| l.len() as u64 == PAGE_WORDS).and_then(|l| {
                let p = self.free_pages.pop()?;
                let lb: &[u8] = unsafe { std::slice::from_raw_parts(l.as_ptr().cast(), (PAGE_WORDS * 4) as usize) };
                self.staging.write(base + cursor, lb);
                page_copies.push(vk::BufferCopy { src_offset: base + cursor, dst_offset: p as u64 * PAGE_WORDS * 4, size: PAGE_WORDS * 4 });
                cursor += PAGE_WORDS * 4;
                Some(p)
            });
            meta[15] = page.map_or(0, |p| p + 1);
            let meta_bytes: Vec<u8> = meta.iter().flat_map(|w| w.to_le_bytes()).collect();
            self.staging.write(base + cursor, &meta_bytes);
            meta_copies.push(vk::BufferCopy { src_offset: base + cursor, dst_offset: index as u64 * META_BYTES, size: META_BYTES });
            cursor += META_BYTES;

            self.slots.insert(m.key, Slot { index, face_off, face_count: count, page });
        }

        // 光照列（每列 128 KB）。
        cursor = cursor.div_ceil(16) * 16;
        while lights.front().is_some() && cursor + crate::lightvol::COLUMN_BYTES + 16 <= STAGING_PER_FRAME {
            let c = lights.pop_front().unwrap();
            cursor += self.light.record_upload(dev, cmd, &self.staging, base + cursor, &c);
        }

        unsafe {
            if !face_copies.is_empty() {
                dev.cmd_copy_buffer(cmd, self.staging.handle, self.faces.handle, &face_copies);
            }
            if !meta_copies.is_empty() {
                dev.cmd_copy_buffer(cmd, self.staging.handle, self.metas.handle, &meta_copies);
            }
            if !page_copies.is_empty() {
                dev.cmd_copy_buffer(cmd, self.staging.handle, self.pages.handle, &page_copies);
            }
        }
        if let Some(input) = input {
            self.record_bodies(dev, cmd, frame, input, &mut cursor, base);
        }
    }

    /// 物体：干格子表上传、每帧的变换、船灯和干格子的查找网格。
    fn record_bodies(&mut self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, input: &FrameInput, cursor: &mut u64, base: u64) {
        let later = self.frame_no + 3;
        let mut copies = Vec::new();
        for (k, codes) in &input.dry_uploads {
            if let Some((off, len)) = self.dry_slots.remove(k) {
                self.deferred.push_back((later, Deferred::Dry(off, len)));
            }
            let Some(codes) = codes else { continue };
            let words = codes.len().div_ceil(4) as u32;
            *cursor = cursor.div_ceil(16) * 16;
            if words == 0 || *cursor + words as u64 * 4 > STAGING_PER_FRAME {
                continue;
            }
            let Some(off) = self.dry_alloc.alloc(words) else { continue };
            let mut bytes = codes.to_vec();
            bytes.resize(words as usize * 4, 0);
            self.staging.write(base + *cursor, &bytes);
            copies.push(vk::BufferCopy { src_offset: base + *cursor, dst_offset: off as u64 * 4, size: words as u64 * 4 });
            *cursor += words as u64 * 4;
            self.dry_slots.insert(*k, (off, words));
        }
        if !copies.is_empty() {
            unsafe { dev.cmd_copy_buffer(cmd, self.staging.handle, self.dry.handle, &copies) };
        }
        // 变换：每个物体 6 个 vec4（3 行旋转 + 平移、干格子最小角 + 偏移、尺寸、参数）。
        let n = input.bodies.len().min(MAX_BODIES);
        if n > 0 {
            let mut words = vec![0u32; n * 24];
            for (k, b) in input.bodies.iter().take(n).enumerate() {
                let w = &mut words[k * 24..k * 24 + 24];
                for r in 0..3 {
                    for c in 0..3 {
                        w[r * 4 + c] = b.rot[r][c].to_bits();
                    }
                    w[r * 4 + 3] = b.pos[r].to_bits();
                }
                match (b.dry, self.dry_slots.get(&(k as u32))) {
                    (Some(d), Some(&(off, _))) => {
                        w[12..15].copy_from_slice(&d.lo.map(|v| v as u32));
                        w[15] = off + 1;
                        w[16..19].copy_from_slice(&d.dim);
                        w[20] = d.base.to_bits();
                        w[21] = d.scale.to_bits();
                        w[22] = d.level.to_bits();
                    }
                    _ => w[15] = 0,
                }
            }
            let bytes: &[u8] = unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), words.len() * 4) };
            self.bodies.write(frame as u64 * MAX_BODIES as u64 * BODY_BYTES, bytes);
        }
        // 查找网格：相机所在的 16³ 格为中心。每格（起点, 灯数 | 船数 << 16），条目先灯后船。
        let cam = input.camera.block;
        let org: glam::IVec3 = (cam >> 4i32) - glam::IVec3::new(DYN_GRID[0] / 2, DYN_GRID[1] / 2, DYN_GRID[2] / 2);
        let dim = glam::IVec3::from(DYN_GRID);
        let mut lists: Vec<(Vec<u32>, Vec<u32>)> = Vec::new();
        let mut cell_of: HashMap<usize, usize> = HashMap::new();
        let mut put = |c: glam::IVec3, v: u32, light: bool| {
            let l: glam::IVec3 = c - org;
            if l.cmplt(glam::IVec3::ZERO).any() || l.cmpge(dim).any() {
                return;
            }
            let i = ((l.y * dim.z + l.z) * dim.x + l.x) as usize;
            let k = *cell_of.entry(i).or_insert_with(|| {
                lists.push((Vec::new(), Vec::new()));
                lists.len() - 1
            });
            if light { lists[k].0.push(v) } else { lists[k].1.push(v) }
        };
        let nl = input.point_lights.len().min(MAX_POINT_LIGHTS);
        for (j, l) in input.point_lights.iter().take(nl).enumerate() {
            let p = glam::IVec3::new(l[0], l[1], l[2]);
            let r = l[3].clamp(0, 15);
            let (a, b): (glam::IVec3, glam::IVec3) = ((p - r) >> 4i32, (p + r) >> 4i32);
            for x in a.x..=b.x {
                for y in a.y..=b.y {
                    for z in a.z..=b.z {
                        put(glam::IVec3::new(x, y, z), j as u32, true);
                    }
                }
            }
        }
        for (k, b) in input.bodies.iter().take(n).enumerate() {
            if b.dry.is_none() || !self.dry_slots.contains_key(&(k as u32)) {
                continue;
            }
            let lo = glam::Vec3::from(b.aabb.0) + input.camera.frac;
            let hi = glam::Vec3::from(b.aabb.1) + input.camera.frac;
            let (a, c): (glam::IVec3, glam::IVec3) = ((cam + lo.floor().as_ivec3()) >> 4i32, (cam + hi.floor().as_ivec3()) >> 4i32);
            let (a, c) = (a.max(org), c.min(org + dim - 1));
            if (c - a).cmplt(glam::IVec3::ZERO).any() || { let e = c - a + 1; e.x * e.y * e.z > 4096 } {
                continue;
            }
            for x in a.x..=c.x {
                for y in a.y..=c.y {
                    for z in a.z..=c.z {
                        put(glam::IVec3::new(x, y, z), k as u32, false);
                    }
                }
            }
        }
        let mut words = vec![0u32; 4 + DYN_CELLS * 2];
        words[0..3].copy_from_slice(&org.to_array().map(|v| v as u32));
        let mut entries: Vec<u32> = Vec::new();
        for (&i, &k) in &cell_of {
            let (ls, ss) = &lists[k];
            let (nls, nss) = (ls.len().min(0xffff), ss.len().min(0xffff));
            if entries.len() + nls + nss > DYN_ENTRIES {
                continue;
            }
            words[4 + i * 2] = entries.len() as u32;
            words[4 + i * 2 + 1] = nls as u32 | (nss as u32) << 16;
            entries.extend_from_slice(&ls[..nls]);
            entries.extend_from_slice(&ss[..nss]);
        }
        let half = frame as u64 * DYN_WORDS as u64 * 4;
        let head: &[u8] = unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), words.len() * 4) };
        self.dyn_grid.write(half, head);
        if !entries.is_empty() {
            let eb: &[u8] = unsafe { std::slice::from_raw_parts(entries.as_ptr().cast(), entries.len() * 4) };
            self.dyn_grid.write(half + (4 + DYN_CELLS * 2) as u64 * 4, eb);
        }
        if nl > 0 {
            let lw: Vec<u32> = input.point_lights[..nl].iter().flat_map(|l| l.map(|v| v as u32)).collect();
            let lb: &[u8] = unsafe { std::slice::from_raw_parts(lw.as_ptr().cast(), lw.len() * 4) };
            self.dyn_grid.write(half + (4 + DYN_CELLS * 2 + DYN_ENTRIES) as u64 * 4, lb);
        }
    }

    /// 物体变换缓冲（阴影也要用）。
    pub fn bodies_buffer(&self) -> &Buffer {
        &self.bodies
    }

    /// 阴影贴图要用的：面、元数据、哪块能画。
    pub fn shadow_buffers(&self) -> (&Buffer, &Buffer, &Buffer, &Buffer) {
        (&self.faces, &self.metas, &self.cover, &self.bodies)
    }

    pub fn fluid_layers(&self) -> &[u32] {
        &self.fluid_layers
    }

    pub fn set_layout(&self) -> vk::DescriptorSetLayout {
        self.set_layout
    }

    /// 方块贴图：16×16 的、64×64 的。
    pub fn arrays(&self) -> (&crate::textures::TextureArray, &crate::textures::TextureArray) {
        (&self.textures, &self.big)
    }

    /// 这一帧画地形用的描述符集。
    pub fn frame_set(&self, frame: usize) -> vk::DescriptorSet {
        self.sets[frame]
    }

    pub fn index_buffer(&self) -> vk::Buffer {
        self.index.handle
    }

    pub fn slot_count(&self) -> u32 {
        self.slot_high
    }

    /// 方块贴图数组的四张（每张 2048 层）、大图数组的视图（实体渲染器画掉落物、粒子、手里的方块用）。
    pub fn block_textures(&self) -> ([vk::ImageView; MAX_PARTS], vk::ImageView) {
        (self.textures.views, self.big.views[0])
    }

    /// 阴影贴图要查镂空：四边形表、材质表、两个贴图数组、采样器。
    pub fn cutout_sources(&self) -> (&Buffer, &Buffer, ([vk::ImageView; MAX_PARTS], vk::ImageView), vk::Sampler) {
        (&self.quads, &self.materials, self.block_textures(), self.textures.sampler)
    }

    /// 在已经开始的半透明渲染里画半透明方块（视口已设好）。帧参数用 record_frame 写好的那份。
    pub fn record_glass(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, input: &FrameInput, swap: Option<Swap>) {
        let n = (input.glass_faces.len() as u64).min(MAX_GLASS) as u32;
        if n == 0 {
            return;
        }
        if self.glass_written[frame].swap(input.glass_gen, std::sync::atomic::Ordering::Relaxed) != input.glass_gen || input.glass_gen == 0 {
            let bytes: &[u8] = unsafe { std::slice::from_raw_parts(input.glass_faces.as_ptr().cast(), n as usize * 8) };
            self.glass_faces.write(frame as u64 * MAX_GLASS * 8, bytes);
        }
        if let Some(s) = swap {
            return s(Part::Glass, false, self.glass_sets[frame], &|| self.draw_glass_sections(dev, cmd, frame, input, n));
        }
        unsafe {
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.draw_glass);
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[self.glass_sets[frame]], &[]);
        }
        self.draw_glass_sections(dev, cmd, frame, input, n);
    }

    fn draw_glass_sections(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, input: &FrameInput, n: u32) {
        unsafe {
            dev.cmd_bind_index_buffer(cmd, self.index.handle, 0, vk::IndexType::UINT32);
            for (i, s) in input.glass_sections.iter().take(MAX_GLASS_DRAWS as usize).enumerate() {
                if s.start + s.count > n {
                    break;
                }
                let mut meta = [0u8; META_BYTES as usize];
                for (k, v) in s.origin.iter().enumerate() {
                    meta[k * 4..k * 4 + 4].copy_from_slice(&v.to_le_bytes());
                }
                if s.body != 0 {
                    let page = self.slots.get(&s.key).and_then(|sl| sl.page).map_or(0, |p| p + 1);
                    meta[56..60].copy_from_slice(&s.body.to_le_bytes());
                    meta[60..64].copy_from_slice(&page.to_le_bytes());
                }
                self.glass_metas.write((frame as u64 * MAX_GLASS_DRAWS + i as u64) * META_BYTES, &meta);
                dev.cmd_draw_indexed(cmd, s.count * 6, 1, 0, (s.start * 4) as i32, i as u32);
            }
        }
    }

    /// 光影包再画一次远景（水在 deferred 以后）。用 record_frame 出的绘制命令。
    pub fn record_distant(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, swap: Swap) {
        swap(Part::Distant, false, self.sets[frame], &|| self.draw_list(dev, cmd, FAR));
    }

    fn draw_list(&self, dev: &ash::Device, cmd: vk::CommandBuffer, list: u64) {
        unsafe {
            dev.cmd_bind_index_buffer(cmd, self.index.handle, 0, vk::IndexType::UINT32);
            dev.cmd_draw_indexed_indirect_count(cmd, self.draws.handle, list * MAX_DRAWS as u64 * 20, self.counters.handle, list * 4, MAX_DRAWS, 20);
        }
    }

    pub fn depth_view(&self) -> vk::ImageView {
        self.size.as_ref().map(|s| s.depth.view).unwrap_or_default()
    }

    pub fn depth_image(&self) -> vk::Image {
        self.size.as_ref().map(|s| s.depth.handle).unwrap_or_default()
    }

    pub fn pending_frees(&self) -> usize {
        self.deferred.len()
    }

    /// 录制本帧的剔除和绘制（写 G-buffer）。调用前两张 G-buffer 图已经处于 COLOR_ATTACHMENT_OPTIMAL。
    #[allow(clippy::too_many_arguments)]
    pub fn record_frame(
        &mut self,
        dev: &ash::Device,
        cmd: vk::CommandBuffer,
        frame: usize,
        color_view: (vk::ImageView, vk::ImageView, vk::ImageView),
        extent: vk::Extent2D,
        input: &FrameInput,
        take: Option<Take>,
        mark: impl Fn(u32),
    ) {
        profile::zone!("terrain_record");
        let size = self.size.as_ref().expect("先调用 resize");
        let swap = take.map(|t| t.draw);
        let aspect = extent.width as f32 / extent.height.max(1) as f32;

        // 帧参数。
        let cam = &input.camera;
        let cull_cam = input.cull_camera.as_ref().unwrap_or(cam);
        // 光影包自己抖
        let jit = if swap.is_some() { Mat4::IDENTITY } else { Mat4::from_translation(Vec3::new(input.jitter[0], input.jitter[1], 0.0)) };
        let vp = jit * cam.view_proj(aspect);
        let cull_vp = jit * cull_cam.view_proj(aspect);
        let planes = frustum_planes(cull_vp);
        let occlusion = input.occlusion && input.cull_camera.is_none();
        let u = FrameUniform {
            view_proj: vp.to_cols_array(),
            cull_view_proj: take.map_or(cull_vp, |t| with_depth_of(cull_vp, t.projection)).to_cols_array(),
            planes,
            cam_block: cam.block.extend(input.min_y).to_array(),
            cam_frac: cam.frac.extend(0.0).to_array(),
            cull_block: cull_cam.block.extend(0).to_array(),
            cull_frac: cull_cam.frac.extend(0.0).to_array(),
            hiz_size: [size.hiz.extent.width as f32, size.hiz.extent.height as f32, size.hiz.mips as f32, 0.0],
            params: [self.slot_high, MAX_DRAWS, occlusion as u32 | (input.gaps as u32) << 1 | (swap.is_some() as u32) << 2 | (!input.smooth_lighting as u32) << 3, input.lod_levels],
            sky: [input.sky[0], input.sky[1], input.sky[2], 0.0],
            radii: [
                [input.lod_radii[0], input.lod_radii[1], input.lod_radii[2], input.lod_radii[3]],
                [input.lod_radii[4], input.lod_radii[5], input.lod_radii[6], input.lod_radii[7]],
            ],
            cracks: std::array::from_fn(|i| input.cracks.get(i).map_or([0, 0, 0, -1], |&(p, layer)| [p[0], p[1], p[2], layer as i32])),
            climate: {
                let w = input.shadow.is_some() as i32;
                self.climate_map.as_ref().map_or([0, 0, 0, w], |c| [c.origin[0], c.origin[1], c.texel, w])
            },
            wind: [input.wind[0], input.wind[1], f32::from_bits((frame * MAX_BODIES) as u32), f32::from_bits((frame * DYN_WORDS) as u32)],
        };
        let ub: &[u8] = unsafe { std::slice::from_raw_parts((&u as *const FrameUniform).cast(), std::mem::size_of::<FrameUniform>()) };
        self.uniforms.write(frame as u64 * UNIFORM_STRIDE, ub);

        let tread = input.tread.len() == TREAD * TREAD;
        if tread || std::mem::replace(&mut self.trodden[frame], tread) {
            let zero = if tread { Vec::new() } else { vec![0u32; TREAD * TREAD] };
            let src = if tread { &input.tread } else { &zero };
            self.tread.write(frame as u64 * TREAD_BYTES, unsafe { std::slice::from_raw_parts(src.as_ptr().cast(), TREAD_BYTES as usize) });
            self.trodden[frame] = tread;
        }

        let groups = self.slot_high.div_ceil(64).max(1);
        let set = self.sets[frame];
        let depth_range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::DEPTH).level_count(1).layer_count(1);
        let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
        let viewport = vk::Viewport { x: 0.0, y: 0.0, width: extent.width as f32, height: extent.height as f32, min_depth: 0.0, max_depth: 1.0 };

        unsafe {
            // 上传、上一帧的一切 → 本帧。简单起见用一个全局屏障（以后再细化）。
            dev.cmd_fill_buffer(cmd, self.counters.handle, 0, vk::WHOLE_SIZE, 0);
            memory_barrier(dev, cmd, vk::PipelineStageFlags2::ALL_COMMANDS, vk::PipelineStageFlags2::ALL_COMMANDS);

            // 第一遍剔除。
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[set], &[]);
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.cull1);
            dev.cmd_dispatch(cmd, groups, 1, 1);
            memory_barrier(
                dev,
                cmd,
                vk::PipelineStageFlags2::COMPUTE_SHADER,
                vk::PipelineStageFlags2::DRAW_INDIRECT | vk::PipelineStageFlags2::VERTEX_SHADER | vk::PipelineStageFlags2::COMPUTE_SHADER,
            );

            // 第一遍绘制（清空颜色和深度）。
            image_barrier(
                dev,
                cmd,
                size.depth.handle,
                depth_range,
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL,
                vk::PipelineStageFlags2::ALL_COMMANDS,
                vk::PipelineStageFlags2::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS,
            );
            self.draw_pass(dev, cmd, set, color_view, size.depth.view, area, viewport, true, swap, 0);
            mark(0);

            // 建 Hi-Z。
            image_barrier(
                dev,
                cmd,
                size.depth.handle,
                depth_range,
                vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL,
                vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL,
                vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS,
                vk::PipelineStageFlags2::COMPUTE_SHADER,
            );
            for m in 0..size.hiz.mips as usize {
                let pipe = if m == 0 { self.hiz_first } else { self.hiz_reduce };
                dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipe);
                dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.hiz_layout, 0, &[size.hiz_sets[m]], &[]);
                let w = (size.hiz.extent.width >> m).max(1);
                let h = (size.hiz.extent.height >> m).max(1);
                dev.cmd_dispatch(cmd, w.div_ceil(8), h.div_ceil(8), 1);
                memory_barrier(dev, cmd, vk::PipelineStageFlags2::COMPUTE_SHADER, vk::PipelineStageFlags2::COMPUTE_SHADER);
            }

            // 第二遍剔除。
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[set], &[]);
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.cull2);
            dev.cmd_dispatch(cmd, groups, 1, 1);
            memory_barrier(
                dev,
                cmd,
                vk::PipelineStageFlags2::COMPUTE_SHADER,
                vk::PipelineStageFlags2::DRAW_INDIRECT | vk::PipelineStageFlags2::VERTEX_SHADER | vk::PipelineStageFlags2::COPY,
            );

            mark(1);
            // 第二遍绘制（保留第一遍的颜色和深度）。
            image_barrier(
                dev,
                cmd,
                size.depth.handle,
                depth_range,
                vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL,
                vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL,
                vk::PipelineStageFlags2::COMPUTE_SHADER,
                vk::PipelineStageFlags2::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS,
            );
            self.draw_pass(dev, cmd, set, color_view, size.depth.view, area, viewport, false, swap, 1);
            mark(2);

            // 统计读回。
            dev.cmd_copy_buffer(
                cmd,
                self.counters.handle,
                self.readback.handle,
                &[vk::BufferCopy { src_offset: 0, dst_offset: frame as u64 * COUNTERS as u64 * 4, size: COUNTERS as u64 * 4 }],
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_pass(
        &self,
        dev: &ash::Device,
        cmd: vk::CommandBuffer,
        set: vk::DescriptorSet,
        color: (vk::ImageView, vk::ImageView, vk::ImageView),
        depth: vk::ImageView,
        area: vk::Rect2D,
        viewport: vk::Viewport,
        clear: bool,
        swap: Option<Swap>,
        phase: u64,
    ) {
        let draw = |k: u64| {
            let list = phase * LISTS as u64 + k;
            unsafe { dev.cmd_draw_indexed_indirect_count(cmd, self.draws.handle, list * MAX_DRAWS as u64 * 20, self.counters.handle, list * 4, MAX_DRAWS, 20) };
        };
        let last = LISTS as u64 - 1;
        if let Some(s) = swap {
            let index = || unsafe { dev.cmd_bind_index_buffer(cmd, self.index.handle, 0, vk::IndexType::UINT32) };
            if phase == 0 {
                s(Part::Distant, true, set, &|| self.draw_list(dev, cmd, FAR));
            }
            s(Part::Solid, clear, set, &|| {
                index();
                (0..FAR).for_each(draw);
            });
            s(Part::Cutout, false, set, &|| {
                index();
                draw(last);
            });
            return;
        }
        let load = if clear { vk::AttachmentLoadOp::CLEAR } else { vk::AttachmentLoadOp::LOAD };
        let att = |v: vk::ImageView| {
            vk::RenderingAttachmentInfo::default()
                .image_view(v)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(load)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue { color: vk::ClearColorValue { float32: [0.0; 4] } })
        };
        let c = [att(color.0), att(color.1), att(color.2)];
        let d = vk::RenderingAttachmentInfo::default()
            .image_view(depth)
            .image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
            .load_op(load)
            .store_op(vk::AttachmentStoreOp::STORE)
            .clear_value(vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 0.0, stencil: 0 } });
        unsafe {
            dev.cmd_begin_rendering(cmd, &vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&c).depth_attachment(&d));
            dev.cmd_set_viewport(cmd, 0, &[viewport]);
            dev.cmd_set_scissor(cmd, 0, &[area]);
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[set], &[]);
            dev.cmd_bind_index_buffer(cmd, self.index.handle, 0, vk::IndexType::UINT32);
            for k in 0..LISTS as u64 {
                if k == 0 || k == last {
                    dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, if k == 0 { self.draw_solid } else { self.draw });
                }
                draw(k);
            }
            dev.cmd_end_rendering(cmd);
        }
    }

    pub fn destroy(&mut self, gpu: &Gpu) {
        if let Some(s) = self.size.take() {
            s.depth.destroy(gpu);
            s.hiz.destroy(gpu);
            unsafe { gpu.device.destroy_descriptor_pool(s.pool, None) };
        }
        unsafe {
            let dev = &gpu.device;
            for p in [self.cull1, self.cull2, self.draw, self.draw_solid, self.draw_glass, self.hiz_first, self.hiz_reduce] {
                dev.destroy_pipeline(p, None);
            }
            dev.destroy_pipeline_layout(self.layout, None);
            dev.destroy_pipeline_layout(self.hiz_layout, None);
            dev.destroy_descriptor_pool(self.pool, None);
            dev.destroy_descriptor_set_layout(self.set_layout, None);
            dev.destroy_descriptor_set_layout(self.hiz_set_layout, None);
        }
        for b in [&self.faces, &self.metas, &self.draws, &self.counters, &self.visible, &self.index, &self.staging, &self.readback, &self.uniforms, &self.materials, &self.quads, &self.glass_faces, &self.glass_metas, &self.climate, &self.tread, &self.bodies, &self.pages, &self.dry, &self.dyn_grid] {
            b.destroy(gpu);
        }
        self.textures.destroy(gpu);
        self.big.destroy(gpu);
        self.light.destroy(gpu);
    }
}

/// 裁剪矩阵里算深度的那一行换成 `gl`（OpenGL 的深度范围，有远平面）反过来的深度。
/// 引擎的投影没有远平面，两种深度差一截（约 近平面 / 远平面），直接比会什么都剔不掉。
fn with_depth_of(clip: Mat4, gl: Mat4) -> Mat4 {
    let (a, b) = (gl.z_axis.z, gl.w_axis.z);
    // 1 - (z/w * 0.5 + 0.5)，其中 z = a * 视图 z + b，w = -视图 z
    let depth = clip.row(3) * 0.5 * (1.0 + a) - Vec4::new(0.0, 0.0, 0.0, 0.5 * b);
    Mat4::from_cols(clip.row(0), clip.row(1), depth, clip.row(3)).transpose()
}

/// 从 view-proj 矩阵提取视锥平面（反向 Z、无限远，所以只用左右上下近 5 个）。
fn frustum_planes(m: Mat4) -> [[f32; 4]; 6] {
    let (r0, r1, r2, r3) = (m.row(0), m.row(1), m.row(2), m.row(3));
    let norm = |p: Vec4| {
        let l = p.truncate().length();
        (p / l).to_array()
    };
    [norm(r3 + r0), norm(r3 - r0), norm(r3 + r1), norm(r3 - r1), norm(r3 - r2), [0.0, 0.0, 0.0, 1.0]]
}

unsafe fn memory_barrier(dev: &ash::Device, cmd: vk::CommandBuffer, src: vk::PipelineStageFlags2, dst: vk::PipelineStageFlags2) {
    let b = [vk::MemoryBarrier2::default()
        .src_stage_mask(src)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_stage_mask(dst)
        .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)];
    unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b)) };
}

#[allow(clippy::too_many_arguments)]
unsafe fn image_barrier(
    dev: &ash::Device,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    range: vk::ImageSubresourceRange,
    old: vk::ImageLayout,
    new: vk::ImageLayout,
    src: vk::PipelineStageFlags2,
    dst: vk::PipelineStageFlags2,
) {
    let b = [vk::ImageMemoryBarrier2::default()
        .old_layout(old)
        .new_layout(new)
        .src_stage_mask(src)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_stage_mask(dst)
        .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)
        .image(image)
        .subresource_range(range)];
    unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b)) };
}

unsafe fn compute_pipeline(dev: &ash::Device, layout: vk::PipelineLayout, module: vk::ShaderModule, entry: &std::ffi::CStr) -> Result<vk::Pipeline, vk::Result> {
    let info = vk::ComputePipelineCreateInfo::default()
        .stage(vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::COMPUTE).module(module).name(entry))
        .layout(layout);
    unsafe { dev.create_compute_pipelines(vk::PipelineCache::null(), &[info], None).map(|p| p[0]).map_err(|(_, e)| e) }
}

unsafe fn draw_pipeline(dev: &ash::Device, layout: vk::PipelineLayout, fs: &std::ffi::CStr) -> Result<vk::Pipeline, vk::Result> {
    let glass = fs == c"fs_glass";
    let code = shader!("terrain");
    unsafe {
        let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
        let stages = [
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(module).name(c"vs_main"),
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(module).name(fs),
        ];
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let viewport = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::BACK)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .line_width(1.0);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let depth = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(if glass { vk::CompareOp::ALWAYS } else { vk::CompareOp::GREATER });
        let blend_att = if glass { crate::glass::blend() } else { [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA); 3] };
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_att);
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
        let formats = [if glass { crate::glass::COLOR_FORMAT } else { ALBEDO_FORMAT }, NORMAL_FORMAT, LIGHT_FORMAT];
        let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats).depth_attachment_format(DEPTH_FORMAT);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&multisample)
            .depth_stencil_state(&depth)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(layout)
            .push_next(&mut rendering);
        let p = dev.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0];
        dev.destroy_shader_module(module, None);
        Ok(p)
    }
}
