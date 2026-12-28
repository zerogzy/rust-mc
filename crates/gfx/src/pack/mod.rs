//! 照 [`shaderpack::plan`] 的规划，用光影包画世界（openspec shaderpack-pipeline）。
//!
//! - 颜色目标一直在 GENERAL 布局，每遍之间一个全局屏障：N 卡上布局不影响速度，写起来不会漏。
//! - 中间画面第 0 行是最下面一行，最后贴到引擎的画面时翻一次。

mod atlas;
mod build;
mod clouds;
mod entity;
mod programs;
mod shadow;
mod sky;
mod store;

use crate::context::Gpu;
use crate::mem::{Buffer, Image, Location, immediate};
use crate::terrain::{DEPTH_FORMAT, FrameInput, Part, Take, Terrain};
use ash::vk;
use build::{ADD, Color, Filter, Program, R, TRANSLUCENT, Texture, barrier, transition};
pub use programs::{Builder, Programs};
use glam::Mat4;
use shaderpack::directives::{Target, buffer_index};
use shaderpack::pixels::Pixels;
use shaderpack::plan::{Clear, FramePlan, Geometry, Pass, shadow_index};
use shaderpack::translate::{ImageSource, SamplerBinding, SamplerKind, TranslatedCompute, TranslatedProgram};
use shaderpack::values::{FrameValues, transform_block, transform_block_at};
use shaderpack::{Outcome, PackDirectives, ShaderProperties, TextureStage, Translated};
use std::collections::{BTreeMap, BTreeSet};

pub use shaderpack::values::{LightMap, Scene};

pub const PUSH_BYTES: u32 = 48;
const FRAMES: usize = crate::FRAMES_IN_FLIGHT;
/// 一个变换块占多少（对齐到 256）。
const TRANSFORM_STRIDE: u64 = 512;
const TRANSFORMS: u64 = 16;
/// 天空的从第几个变换起：地平线，再是 [`sky::Sky::items`]，最多 6 个。
const SKY_TRANSFORM: u64 = 3;
/// 手：位置已经在相机空间里的、还是世界方向的。
const HAND_TRANSFORM: u64 = 10;
/// 远景：主画面的视图，远景的投影。
const DH_TRANSFORM: u64 = 12;
/// 云：主画面的视图和投影，带位置的偏移和云的颜色。
const CLOUD_TRANSFORM: u64 = 13;
/// 实体的描述符集最多几份：程序 × 贴图。
const ENTITY_SETS: u32 = 1024;
const GENERAL: vk::ImageLayout = vk::ImageLayout::GENERAL;
const DEPTH_READ: vk::ImageLayout = vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL;
const DEPTH_WRITE: vk::ImageLayout = vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL;
const COLOR: vk::ImageAspectFlags = vk::ImageAspectFlags::COLOR;
const DEPTH: vk::ImageAspectFlags = vk::ImageAspectFlags::DEPTH;

/// 材质、四边形对应的方块编号，照 shaderpack 的 pull.glsl 排：
/// 低 16 位有符号的编号（没有是 -1），再 4 位渲染类型，再 4 位远景的材质（DH_BLOCK_*），再 8 位自发光。
#[derive(Clone, Debug, Default)]
pub struct BlockIds {
    pub materials: Vec<u32>,
    pub quads: Vec<u32>,
    pub water: u32,
    pub lava: u32,
    /// 实体的编号，名字带命名空间
    pub entities: BTreeMap<String, i32>,
}

/// 编好的一整套，后台线程做好交进来。
pub struct PackSource {
    pub name: String,
    pub plan: FramePlan,
    pub translated: Translated,
    pub directives: PackDirectives,
    pub properties: ShaderProperties,
    pub values: FrameValues,
    /// 包自带的贴图，前面的优先
    pub textures: Vec<CustomTexture>,
    pub ids: BlockIds,
    /// 太阳和月相的贴图（排法见 sky.rs）：尺寸、RGBA
    pub celestial: Option<([u32; 2], Vec<u8>)>,
    /// 原版的云图 clouds.png：尺寸、RGBA
    pub clouds: Option<([u32; 2], Vec<u8>)>,
    pub stars: Vec<sky::Quad>,
}

/// `texture.<阶段>.<采样器>`、`customTexture.<采样器>`、`texture.noise`（采样器是 noisetex）给的贴图。
pub struct CustomTexture {
    /// 只在哪个阶段用；`None` 是都用
    pub stage: Option<TextureStage>,
    pub sampler: String,
    pub content: Content,
}

pub enum Content {
    /// `dim`：1、2、3 维；`raw`：是原始数据，不是 PNG
    Pixels { dim: u32, pixels: Pixels, blur: bool, clamp: bool, raw: bool },
    LightMap,
    /// 方块图集
    Atlas,
}

/// 画实体要向别的渲染器借的。
#[derive(Clone, Copy)]
pub struct Others<'a> {
    pub mobs: &'a crate::mobs::MobRenderer,
    pub models: &'a crate::models::ModelRenderer,
    pub entities: Option<&'a crate::entity::EntityRenderer>,
    /// 界面图集，存的是 sRGB 数值
    pub gui: vk::ImageView,
}

type Parts<'a> = (&'a Buffer, (&'a Buffer, u64), (&'a Buffer, u64));

struct FullPass {
    pass: Pass,
    /// 只跑计算的没有
    program: Option<Program>,
    /// 先依次跑的计算着色器，[`Translated::computes`] 的键
    computes: Vec<(String, Program)>,
}

/// 跟着窗口大小走的。
struct Sized {
    color: BTreeMap<u32, [Color; 2]>,
    /// depthtex1、depthtex2
    depth: [Image; 2],
    /// dhDepthTex0、dhDepthTex1；包不画远景时没有
    distant: Option<[Image; 2]>,
    output: Color,
    pool: vk::DescriptorPool,
    /// 和 [`Programs::passes`] 对应：全屏程序的（没有就是空的），各个计算着色器的
    pass_sets: Vec<(vk::DescriptorSet, Vec<vk::DescriptorSet>)>,
    geometry_sets: BTreeMap<Geometry, vk::DescriptorSet>,
    blit_set: vk::DescriptorSet,
    entity_pool: vk::DescriptorPool,
    entity_sets: BTreeMap<(Geometry, entity::Skin), vk::DescriptorSet>,
    extent: vk::Extent2D,
}

struct Shadow {
    color: BTreeMap<u32, [Color; 2]>,
    /// shadowtex0、shadowtex1
    depth: [Image; 2],
    cull: Option<shadow::Cull>,
}

struct Blit {
    pipeline: vk::Pipeline,
    layout: vk::PipelineLayout,
    set_layout: vk::DescriptorSetLayout,
}

pub struct PackRenderer {
    source: PackSource,
    /// begin、shadowcomp、prepare、deferred、composite、final，依次接在一起
    built: Programs,
    /// 顶点缓冲和按多远的视距做的
    sky: Option<(sky::Sky, Buffer, f32)>,
    celestial: Texture,
    clouds: clouds::Clouds,
    entities: entity::Entities,
    /// 引擎的皮肤是 sRGB 格式，读出来是线性的；光影包要原来的数值，各抄一份
    skins: BTreeMap<entity::Skin, Image>,
    /// 抄的是皮肤大图的第几版。
    player_version: u64,
    overlay: Texture,
    pool: vk::DescriptorPool,
    frame_sets: [vk::DescriptorSet; FRAMES],
    table_set: vk::DescriptorSet,
    frame_buffer: Buffer,
    frame_stride: u64,
    transforms: Buffer,
    quad: Buffer,
    table: Buffer,
    atlas: atlas::Atlas,
    /// 顶替没有的贴图
    blanks: BTreeMap<(u32, bool, u32), Texture>,
    white: Texture,
    flat_normal: Texture,
    noise: Texture,
    /// 和 [`PackSource::textures`] 对应
    custom: Vec<Option<Texture>>,
    light: Texture,
    light_staging: Buffer,
    /// 画面中心的深度：读回、平滑值、给着色器的 1×1
    center: (Buffer, Option<f32>, Texture),
    samplers: BTreeMap<Filter, vk::Sampler>,
    shadow: Shadow,
    blit: Blit,
    /// 环境变量 `RMC_PACK_VIEW=<编号>[@<程序>]`：贴屏的换成那个 colortex，给了程序的只画到它为止
    peek: Option<(u32, Option<usize>)>,
    /// 显卡一次最多派发多少组
    most_groups: [u32; 3],
    store: store::Store,
    sized: Option<Sized>,
    fresh: bool,
}

/// 全屏四边形的顶点：位置 0～1、uv。
const QUAD: [[f32; 5]; 6] = [
    [0.0, 0.0, 0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0, 1.0, 0.0],
    [1.0, 1.0, 0.0, 1.0, 1.0],
    [0.0, 0.0, 0.0, 0.0, 0.0],
    [1.0, 1.0, 0.0, 1.0, 1.0],
    [0.0, 1.0, 0.0, 0.0, 1.0],
];
const CONSTANT_AT: u64 = 256;

fn floats(v: impl IntoIterator<Item = f32>) -> Vec<u8> {
    v.into_iter().flat_map(f32::to_le_bytes).collect()
}

fn words(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// 程序的名字（去掉目录）。
fn stem(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn compiled<'a>(t: &'a Translated, path: &str) -> &'a TranslatedProgram {
    match t.programs.get(path) {
        Some(Outcome::Ok(p)) => p,
        // 规划只收翻译得过的
        o => unreachable!("{path}: {o:?}"),
    }
}

/// 哪些目标有计算着色器直接读写。
fn stored(t: &Translated, built: &Programs) -> BTreeSet<Target> {
    let keys = built.passes.iter().flat_map(|p| &p.computes);
    keys.filter_map(|(k, _)| t.computes.get(k)?.as_ref().ok()).flat_map(|c| &c.images).filter_map(|i| if let ImageSource::Target(t) = i.source { Some(t) } else { None }).collect()
}

/// 正在给谁配贴图。
#[derive(Clone, Copy)]
enum For<'a> {
    Pass(&'a Pass, bool),
    Geometry(Geometry),
}

impl PackRenderer {
    /// `built` 是照同一个 `source` 建的（[`Builder::build`]）。
    pub fn new(gpu: &Gpu, terrain: &Terrain, mobs: Parts, models: Parts, mut source: PackSource, built: Programs) -> R<PackRenderer> {
        use vk::BufferUsageFlags as U;
        use vk::DescriptorType as T;
        let dev = &gpu.device;
        let plan = &source.plan;
        let frame_stride = (source.translated.frame.size as u64).max(16).next_multiple_of(256);
        let frame_buffer = Buffer::new(gpu, frame_stride * FRAMES as u64, U::UNIFORM_BUFFER, Location::Upload)?;
        let transforms = Buffer::new(gpu, TRANSFORM_STRIDE * TRANSFORMS * FRAMES as u64, U::UNIFORM_BUFFER, Location::Upload)?;
        let quad = Buffer::new(gpu, CONSTANT_AT + build::CONSTANT_BYTES, U::VERTEX_BUFFER, Location::Upload)?;
        quad.write(0, &floats(QUAD.into_iter().flatten()));
        quad.write(CONSTANT_AT, &[floats([1.0; 4]), vec![0; build::CONSTANT_BYTES as usize - 16]].concat());

        let atlas = atlas::Atlas::new(gpu, terrain)?;
        let mut head = atlas.header.to_vec();
        head[4] = 16 + source.ids.materials.len() as u32;
        (head[7], head[8]) = (source.ids.water, source.ids.lava);
        let bytes = [words(&head), words(&source.ids.materials), words(&source.ids.quads)].concat();
        let table = Buffer::new(gpu, bytes.len() as u64, U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let staging = Buffer::new(gpu, bytes.len() as u64, U::TRANSFER_SRC, Location::Upload)?;
        staging.write(0, &bytes);
        immediate(gpu, |cmd| unsafe {
            dev.cmd_copy_buffer(cmd, staging.handle, table.handle, &[vk::BufferCopy { src_offset: 0, dst_offset: 0, size: table.size }]);
        })?;
        staging.destroy(gpu);

        let layouts = built.layouts;
        let n = FRAMES as u32;
        let size = |ty, descriptor_count| vk::DescriptorPoolSize { ty, descriptor_count };
        let sizes = [size(T::UNIFORM_BUFFER, n), size(T::UNIFORM_BUFFER_DYNAMIC, n), size(T::STORAGE_BUFFER, 1)];
        let (pool, sets) = unsafe {
            let pool = dev.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(n + 1).pool_sizes(&sizes), None)?;
            let list = [layouts[0], layouts[0], layouts[2]];
            (pool, dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&list))?)
        };
        let info = |b: &Buffer, offset, range| [vk::DescriptorBufferInfo { buffer: b.handle, offset, range }];
        for (i, set) in sets[..FRAMES].iter().enumerate() {
            let a = info(&frame_buffer, i as u64 * frame_stride, frame_stride);
            let b = info(&transforms, 0, TRANSFORM_STRIDE);
            let w = |b, t| vk::WriteDescriptorSet::default().dst_set(*set).dst_binding(b).descriptor_type(t);
            unsafe { dev.update_descriptor_sets(&[w(0, T::UNIFORM_BUFFER).buffer_info(&a), w(1, T::UNIFORM_BUFFER_DYNAMIC).buffer_info(&b)], &[]) };
        }
        let t = info(&table, 0, vk::WHOLE_SIZE);
        unsafe { dev.update_descriptor_sets(&[vk::WriteDescriptorSet::default().dst_set(sets[FRAMES]).dst_binding(0).descriptor_type(T::STORAGE_BUFFER).buffer_info(&t)], &[]) };

        // 顶替用的贴图
        let mut blanks = BTreeMap::new();
        let used = built.all().flat_map(|p| &p.samplers);
        for s in used {
            let (kind, format) = match s.kind {
                SamplerKind::Int => (1, vk::Format::R8G8B8A8_SINT),
                SamplerKind::Uint => (2, vk::Format::R8G8B8A8_UINT),
                _ => (0, vk::Format::R8G8B8A8_UNORM),
            };
            if let std::collections::btree_map::Entry::Vacant(e) = blanks.entry((s.dim, s.array, kind)) {
                e.insert(Texture::new(gpu, s.dim, s.array, [1, 1, 1], format, &[])?);
            }
        }
        let rgba = vk::Format::R8G8B8A8_UNORM;
        let white = Texture::new(gpu, 2, false, [1, 1, 1], rgba, &[255; 4])?;
        // PBRType.NORMAL 的默认值
        let flat_normal = Texture::new(gpu, 2, false, [1, 1, 1], rgba, &[127, 127, 255, 255])?;
        let n = if source.textures.iter().any(|t| t.sampler == "noisetex") { 1 } else { source.directives.noise_resolution.clamp(1, 8192) };
        let noise = Texture::new(gpu, 2, false, [n, n, 1], rgba, &noise(n))?;
        let celestial = match &source.celestial {
            Some((size, px)) => Texture::new(gpu, 2, false, [size[0], size[1], 1], rgba, px)?,
            None => Texture::new(gpu, 2, false, [1, 1, 1], rgba, &[0; 4])?,
        };
        let clouds = clouds::Clouds::new(source.clouds.take(), built.geometry.contains_key(&Geometry::Clouds));
        let light = Texture::new(gpu, 2, false, [16, 16, 1], rgba, &[255; 1024])?;
        // 内容传上去就不用留着了
        let custom = (source.textures.iter_mut())
            .map(|t| match &mut t.content {
                Content::Pixels { dim, pixels, .. } => {
                    let bytes = std::mem::take(&mut pixels.bytes);
                    Texture::new(gpu, *dim, false, pixels.size, build::format(pixels.format).vk, &bytes).map(Some)
                }
                _ => Ok(None),
            })
            .collect::<R<Vec<_>>>()?;
        let peek = std::env::var("RMC_PACK_VIEW").ok().and_then(|v| {
            let (n, at) = v.split_once('@').map_or((v.as_str(), None), |(n, p)| (n, built.passes.iter().position(|x| x.pass.program.ends_with(&format!("/{p}")))));
            Some((n.parse().ok()?, at))
        });
        let overlay = Texture::new(gpu, 2, false, [16, 16, 1], rgba, &entity::overlay())?;
        let entities = entity::Entities::new(gpu, [mobs, models])?;
        let light_staging = Buffer::new(gpu, 1024 * FRAMES as u64, U::TRANSFER_SRC, Location::Upload)?;
        let center = (
            Buffer::new(gpu, 4 * FRAMES as u64, U::TRANSFER_DST, Location::Readback)?,
            None,
            Texture::new(gpu, 2, false, [1, 1, 1], vk::Format::R32_SFLOAT, &1f32.to_le_bytes())?,
        );
        center.0.write(0, &[0; 4 * FRAMES]);
        use Filter::*;
        let mut samplers = BTreeMap::new();
        for f in [Nearest, Linear, Mipped, NearestMipped, LinearRepeat, NearestRepeat, Atlas, Compare] {
            samplers.insert(f, build::sampler(gpu, f)?);
        }

        let edge = source.directives.shadow.resolution.clamp(1, gpu.props.limits.max_image_dimension2_d);
        // 没有阴影这一遍时也要有图：读出来是"没有遮挡"
        let edge = if plan.shadow { edge } else { 1 };
        let extent = vk::Extent2D { width: edge, height: edge };
        let usage = vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::TRANSFER_DST;
        let depth = || Image::new(gpu, extent, DEPTH_FORMAT, usage, DEPTH, 1);
        let mut color = BTreeMap::new();
        for n in plan.shadow_targets.keys() {
            let mip = source.directives.shadow.color.get(*n as usize).is_some_and(|c| c.mipmap);
            let storage = stored(&source.translated, &built).contains(&Target::ShadowColor(*n));
            let make = || Color::new(gpu, [edge; 2], build::format(&plan.shadow_targets[n].format), mip, storage);
            color.insert(*n, [make()?, make()?]);
        }
        let cull = if plan.shadow { Some(shadow::Cull::new(gpu, terrain)?) } else { None };
        let shadow = Shadow { color, depth: [depth()?, depth()?], cull };
        immediate(gpu, |cmd| {
            let undefined = vk::ImageLayout::UNDEFINED;
            for i in &shadow.depth {
                transition(dev, cmd, &[(i.handle, DEPTH, undefined, vk::ImageLayout::TRANSFER_DST_OPTIMAL)]);
                let one = vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 };
                unsafe { dev.cmd_clear_depth_stencil_image(cmd, i.handle, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &one, &[build::range(DEPTH)]) };
                transition(dev, cmd, &[(i.handle, DEPTH, vk::ImageLayout::TRANSFER_DST_OPTIMAL, DEPTH_READ)]);
            }
            for (n, pair) in &shadow.color {
                for c in pair {
                    transition(dev, cmd, &[(c.image.handle, COLOR, undefined, GENERAL)]);
                    clear(dev, cmd, c, plan.shadow_targets[n].first, [0.0; 3]);
                }
            }
        })?;

        let blit = Blit::new(gpu, peek.is_some())?;
        Ok(PackRenderer {
            built,
            sky: None,
            celestial,
            clouds,
            custom,
            entities,
            skins: BTreeMap::new(),
            player_version: 0,
            overlay,
            pool,
            frame_sets: std::array::from_fn(|i| sets[i]),
            table_set: sets[FRAMES],
            frame_buffer,
            frame_stride,
            transforms,
            quad,
            table,
            atlas,
            blanks,
            white,
            flat_normal,
            noise,
            light,
            light_staging,
            center,
            samplers,
            shadow,
            blit,
            peek,
            most_groups: gpu.props.limits.max_compute_work_group_count,
            store: store::Store::default(),
            sized: None,
            fresh: true,
            source,
        })
    }

    /// 见 [`clouds::Clouds::covers`]。
    pub fn cloud_at(&self, scene: &Scene, at: [f32; 2], margin: f32) -> Option<bool> {
        self.clouds.covers(scene, at, margin)
    }

    pub fn name(&self) -> &str {
        &self.source.name
    }

    /// 窗口大小变了（调用前 GPU 必须空闲）。`target` 是引擎贴屏前的那一张。
    pub fn resize(&mut self, gpu: &Gpu, extent: vk::Extent2D, terrain: &Terrain, target: vk::ImageView) -> R<()> {
        if let Some(s) = self.sized.take() {
            s.destroy(gpu);
        }
        let dev = &gpu.device;
        let plan = &self.source.plan;
        let mipped: BTreeSet<u32> =
            self.built.passes.iter().enumerate().filter(|(i, _)| !(self.built.ends[0]..self.built.ends[1]).contains(i)).flat_map(|(_, p)| &p.pass.mipmaps).copied().collect();
        let screen = [extent.width, extent.height];
        self.store.resize(gpu, &self.source.properties, screen)?;
        let mut color = BTreeMap::new();
        let stored = stored(&self.source.translated, &self.built);
        for (n, t) in &plan.targets {
            let make = || Color::new(gpu, t.pixels(screen), build::format(&t.format), mipped.contains(n), stored.contains(&Target::Color(*n)));
            color.insert(*n, [make()?, make()?]);
        }
        let usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
        let depth = || Image::new(gpu, extent, DEPTH_FORMAT, usage, DEPTH, 1);
        let depth = [depth()?, depth()?];
        let own = usage | vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC;
        let far = || Image::new(gpu, extent, DEPTH_FORMAT, own, DEPTH, 1);
        let distant = if self.built.geometry.contains_key(&Geometry::DhTerrain) { Some([far()?, far()?]) } else { None };
        let output = Color::new(gpu, screen, build::format("RGBA8"), false, false)?;
        immediate(gpu, |cmd| {
            let u = vk::ImageLayout::UNDEFINED;
            let all = color.values().flatten().chain([&output]).map(|c| (c.image.handle, COLOR, u, GENERAL));
            let depths = depth.iter().map(|d| (d.handle, DEPTH, u, DEPTH_READ));
            transition(dev, cmd, &all.chain(depths).collect::<Vec<_>>());
            // 头一帧在画远景之前就有程序读
            for d in distant.iter().flatten() {
                let to = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
                transition(dev, cmd, &[(d.handle, DEPTH, u, to)]);
                unsafe { dev.cmd_clear_depth_stencil_image(cmd, d.handle, to, &vk::ClearDepthStencilValue::default(), &[build::range(DEPTH)]) };
                transition(dev, cmd, &[(d.handle, DEPTH, to, DEPTH_READ)]);
            }
        })?;

        // 每条管线一份，天空的几条共用，只会多不会少
        let sets = self.built.all().count();
        let images: usize = self.built.all().map(|p| p.samplers.len()).sum();
        let size = |ty, n: usize| vk::DescriptorPoolSize { ty, descriptor_count: n as u32 + 2 };
        let written = self.built.all().map(|p| p.images.len()).sum();
        let buffers = self.built.all().map(|p| p.buffers.len()).sum();
        let sizes = [size(vk::DescriptorType::SAMPLED_IMAGE, images), size(vk::DescriptorType::SAMPLER, images), size(vk::DescriptorType::STORAGE_IMAGE, written), size(vk::DescriptorType::STORAGE_BUFFER, buffers)];
        let pool = unsafe { dev.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(sets as u32 + 1).pool_sizes(&sizes), None)? };
        let make = |layout| -> R<vk::DescriptorSet> {
            unsafe { Ok(dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[layout]))?[0]) }
        };
        let blit_set = make(self.blit.set_layout)?;
        let most = |of: fn(&Program) -> usize| self.built.geometry.values().map(|g| of(&g.program) as u32).max().unwrap_or(0).max(1) * ENTITY_SETS;
        use vk::DescriptorType as T;
        let sizes = [(T::SAMPLED_IMAGE, most(|p| p.samplers.len())), (T::SAMPLER, most(|p| p.samplers.len())), (T::STORAGE_IMAGE, most(|p| p.images.len())), (T::STORAGE_BUFFER, most(|p| p.buffers.len()))]
            .map(|(ty, descriptor_count)| vk::DescriptorPoolSize { ty, descriptor_count });
        let entity_pool = unsafe { dev.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(ENTITY_SETS).pool_sizes(&sizes), None)? };
        let from = if plan.last.is_some() { &output } else { &color[&0][plan.copy_alt as usize] };
        let peeked = self.peek.and_then(|(n, at)| {
            // 那个程序跑完以后，正在读的是哪一张
            let alt = at.map_or(plan.swaps.contains(&n), |i| {
                let p = &self.built.passes[i].pass;
                p.reads.contains(&n) != p.writes.iter().any(|w| w.target == n)
            });
            Some(&color.get(&n)?[alt as usize])
        });
        let from = peeked.unwrap_or(from);
        for (b, view) in [(0, from.read()), (1, target)] {
            let i = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: GENERAL }];
            let w = vk::WriteDescriptorSet::default().dst_set(blit_set).dst_binding(b).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&i);
            unsafe { dev.update_descriptor_sets(&[w], &[]) };
        }
        let mut s = Sized { color, depth, distant, output, pool, pass_sets: Vec::new(), geometry_sets: BTreeMap::new(), blit_set, entity_pool, entity_sets: BTreeMap::new(), extent };
        for (i, p) in self.built.passes.iter().enumerate() {
            let ends = &self.built.ends;
            let who = For::Pass(&p.pass, (ends[0]..ends[1]).contains(&i) || (ends[6]..ends[7]).contains(&i));
            let mut computes = Vec::new();
            for (_, c) in &p.computes {
                let set = make(c.set_layout)?;
                self.fill(dev, &s, terrain, set, c, who, None);
                computes.push(set);
            }
            let set = match &p.program {
                Some(program) => {
                    let set = make(program.set_layout)?;
                    self.fill(dev, &s, terrain, set, program, who, None);
                    set
                }
                None => vk::DescriptorSet::null(),
            };
            s.pass_sets.push((set, computes));
        }
        for (&g, d) in &self.built.geometry {
            let set = make(d.program.set_layout)?;
            self.fill(dev, &s, terrain, set, &d.program, For::Geometry(g), None);
            s.geometry_sets.insert(g, set);
        }
        // 同一个程序的几条管线布局一样，共用一份
        for (g, k) in [(Geometry::SkyBasic, 0), (Geometry::SkyTextured, 3)] {
            if let Some(d) = &self.built.sky_draws[k] {
                let set = make(d.program.set_layout)?;
                self.fill(dev, &s, terrain, set, &d.program, For::Geometry(g), None);
                s.geometry_sets.insert(g, set);
            }
        }
        self.sized = Some(s);
        self.fresh = true;
        Ok(())
    }

    fn compute(&self, key: &str) -> &TranslatedCompute {
        match self.source.translated.computes.get(key) {
            Some(Ok(c)) => c,
            // 建了管线的都翻译得过
            o => unreachable!("{key}: {o:?}"),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill(&self, dev: &ash::Device, s: &Sized, terrain: &Terrain, set: vk::DescriptorSet, program: &Program, who: For, skin: Option<vk::ImageView>) {
        let list = &program.samplers;
        let water = list.iter().any(|b| b.name == "watershadow");
        for b in list {
            let (mut view, mut layout, mut filter) = self.custom(b, who).or_else(|| self.store.sampled(b)).unwrap_or_else(|| self.texture(s, terrain, b, who, water));
            if let (Some(v), "gtexture" | "tex" | "texture") = (skin, b.name.as_str()) {
                (view, layout, filter) = (v, GENERAL, Filter::Nearest);
            }
            let i = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: layout }];
            let f = [vk::DescriptorImageInfo { sampler: self.samplers[&filter], ..Default::default() }];
            let w = |n, t| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(n).descriptor_type(t);
            let list = [w(b.binding, vk::DescriptorType::SAMPLED_IMAGE).image_info(&i), w(b.binding + 1, vk::DescriptorType::SAMPLER).image_info(&f)];
            unsafe { dev.update_descriptor_sets(&list, &[]) };
        }
        for i in &program.images {
            // 颜色目标是正在读的那一张（IrisImages.java），只有计算着色器有
            let view = match (&i.source, who) {
                (ImageSource::Custom(name), _) => self.store.image(name),
                (ImageSource::Target(Target::Color(n)), For::Pass(p, _)) => s.color[n][p.reads.contains(n) as usize].write(),
                (ImageSource::Target(Target::ShadowColor(n)), For::Pass(p, shadow)) => {
                    let read = if shadow { &p.reads } else { &self.source.plan.shadow_read };
                    self.shadow.color[n][read.contains(n) as usize].write()
                }
                _ => continue,
            };
            let info = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: GENERAL }];
            let w = vk::WriteDescriptorSet::default().dst_set(set).dst_binding(i.binding).descriptor_type(vk::DescriptorType::STORAGE_IMAGE);
            unsafe { dev.update_descriptor_sets(&[w.image_info(&info)], &[]) };
        }
        for b in &program.buffers {
            let info = [vk::DescriptorBufferInfo { buffer: self.store.buffer(b.number), offset: 0, range: vk::WHOLE_SIZE }];
            let w = vk::WriteDescriptorSet::default().dst_set(set).dst_binding(b.binding).descriptor_type(vk::DescriptorType::STORAGE_BUFFER);
            unsafe { dev.update_descriptor_sets(&[w.buffer_info(&info)], &[]) };
        }
    }

    /// 包里给了贴图顶替的（CustomTextureSamplerInterceptor.java）。原始数据的要维数也对得上；
    /// PNG 顶替的目标在这个阶段里翻过以后就不顶替了。
    fn custom(&self, b: &SamplerBinding, who: For) -> Option<(vk::ImageView, vk::ImageLayout, Filter)> {
        let stage = match who {
            For::Geometry(_) => TextureStage::Gbuffers,
            For::Pass(p, _) => shaderpack::translate::texture_stage(p.program.rsplit('/').next().unwrap_or(&p.program)),
        };
        let index = buffer_index(&b.name);
        let turned = |p: &Pass| index.is_some_and(|n| p.turned.contains(&n));
        self.source.textures.iter().zip(&self.custom).find_map(|(t, image)| {
            let named = t.sampler == b.name || index.is_some() && buffer_index(&t.sampler) == index;
            if !named || t.stage.is_some_and(|s| s != stage) || b.array {
                return None;
            }
            let late = matches!(who, For::Pass(p, _) if turned(p));
            Some(match &t.content {
                Content::Pixels { dim, pixels, blur, clamp, raw } => {
                    if *dim != b.dim || build::format(pixels.format).kind != b.kind || late && !raw {
                        return None;
                    }
                    let filter = match (blur, clamp) {
                        (true, true) => Filter::Linear,
                        (true, false) => Filter::LinearRepeat,
                        (false, true) => Filter::Nearest,
                        (false, false) => Filter::NearestRepeat,
                    };
                    (image.as_ref()?.view, GENERAL, filter)
                }
                _ if late || b.dim != 2 || b.kind != SamplerKind::Float => return None,
                Content::LightMap => (self.light.view, GENERAL, Filter::Linear),
                Content::Atlas => (self.atlas.view(), GENERAL, Filter::Atlas),
            })
        })
    }

    /// 一个采样器名字对应哪张图、什么布局、怎么采样（IrisSamplers.java）。
    fn texture(&self, s: &Sized, terrain: &Terrain, b: &SamplerBinding, who: For, water: bool) -> (vk::ImageView, vk::ImageLayout, Filter) {
        let kind = match b.kind {
            SamplerKind::Int => 1,
            SamplerKind::Uint => 2,
            _ => 0,
        };
        let blank = (self.blanks[&(b.dim, b.array, kind)].view, GENERAL, Filter::Nearest);
        if b.dim != 2 || b.array {
            return blank;
        }
        let of = |c: &Color, mipped: bool| {
            let same = c.format.kind == if b.kind == SamplerKind::Shadow { SamplerKind::Float } else { b.kind };
            let filter = match (c.format.kind, mipped) {
                (SamplerKind::Float, true) => Filter::Mipped,
                (SamplerKind::Float, false) => Filter::Linear,
                (_, true) => Filter::NearestMipped,
                (_, false) => Filter::Nearest,
            };
            if same { (c.read(), GENERAL, filter) } else { blank }
        };
        if let Some(n) = buffer_index(&b.name) {
            return match who {
                For::Pass(p, false) => s.color.get(&n).map_or(blank, |c| of(&c[p.reads.contains(&n) as usize], p.mipmaps.contains(&n))),
                // 几何体阶段 0～3 号不给，和 Iris 一样
                For::Geometry(g) if n >= 4 => {
                    let plan = &self.source.plan;
                    let flipped = plan.flips(g);
                    s.color.get(&n).map_or(blank, |c| of(&c[flipped.contains(&n) as usize], false))
                }
                _ => blank,
            };
        }
        // 正在画的阴影图不能同时读
        let drawing_shadow = matches!(who, For::Geometry(g) if g.is_shadow());
        if drawing_shadow && (shadow_index(&b.name).is_some() || b.name.contains("shadow")) {
            return blank;
        }
        if let Some(n) = shadow_index(&b.name) {
            let alt = matches!(who, For::Pass(p, true) if p.reads.contains(&n)) || (!matches!(who, For::Pass(_, true)) && self.source.plan.shadow_read.contains(&n));
            let mip = self.source.directives.shadow.color.get(n as usize).is_some_and(|c| c.mipmap);
            return self.shadow.color.get(&n).map_or(blank, |c| of(&c[alt as usize], mip));
        }
        let shadow = |i: usize| {
            let d = &self.source.directives.shadow.depth[i];
            let filter = match b.kind {
                SamplerKind::Shadow => Filter::Compare,
                _ if d.nearest || !d.hardware_filtering => Filter::Nearest,
                _ => Filter::Linear,
            };
            (self.shadow.depth[i].view, DEPTH_READ, filter)
        };
        // 没有远景时给主画面的深度（DHCompat.depthBinding）
        let name = match (b.name.as_str(), &s.distant) {
            ("dhDepthTex" | "dhDepthTex0", Some([zero, one])) => {
                // 正在画的不能同时读
                let i = if matches!(who, For::Pass(..)) { zero } else { one };
                return (i.view, DEPTH_READ, Filter::Nearest);
            }
            ("dhDepthTex1", Some([_, one])) => return (one.view, DEPTH_READ, Filter::Nearest),
            ("dhDepthTex" | "dhDepthTex0", None) => "depthtex0",
            ("dhDepthTex1", None) => "depthtex1",
            (n, _) => n,
        };
        match name {
            // 正在画的那一张不能同时读，几何体阶段给不透明画完时抄的
            "depthtex0" | "gdepthtex" if matches!(who, For::Pass(..)) => (terrain.depth_view(), DEPTH_READ, Filter::Nearest),
            "depthtex0" | "gdepthtex" | "depthtex1" => (s.depth[0].view, DEPTH_READ, Filter::Nearest),
            "depthtex2" => (s.depth[1].view, DEPTH_READ, Filter::Nearest),
            // 写了 watershadow 时 shadow 是第 1 张，没写是第 0 张
            "shadow" if water => shadow(1),
            "shadowtex0" | "shadowtex0HW" | "shadowtex0DH" | "watershadow" | "shadow" => shadow(0),
            "shadowtex1" | "shadowtex1HW" | "shadowtex1DH" => shadow(1),
            "noisetex" => (self.noise.view, GENERAL, Filter::LinearRepeat),
            "gtexture" | "tex" | "texture" if matches!(who, For::Geometry(Geometry::SkyBasic | Geometry::Clouds)) => (self.white.view, GENERAL, Filter::Nearest),
            "gtexture" | "tex" | "texture" if matches!(who, For::Geometry(Geometry::SkyTextured)) => (self.celestial.view, GENERAL, Filter::Nearest),
            "gtexture" | "tex" | "texture" => (self.atlas.view(), GENERAL, Filter::Atlas),
            "lightmap" => (self.light.view, GENERAL, Filter::Linear),
            "iris_overlay" => (self.overlay.view, GENERAL, Filter::Nearest),
            "normals" => (self.flat_normal.view, GENERAL, Filter::Nearest),
            "iris_centerDepthSmooth" => (self.center.2.view, GENERAL, Filter::Nearest),
            _ => blank,
        }
    }

    /// 画一帧世界，结果写进 `target`（GENERAL 布局、线性颜色）。地形的上传要已经录好。
    #[allow(clippy::too_many_arguments)]
    pub fn record(&mut self, gpu: &Gpu, cmd: vk::CommandBuffer, frame: usize, terrain: &mut Terrain, others: Others, input: &FrameInput, scene: &Scene, target: vk::ImageView, mark: &dyn Fn(u32)) {
        profile::zone!("pack_record");
        let dev = &gpu.device;
        self.sky_buffer(gpu, scene.far);
        let batches = self.entities.prepare(dev, cmd, frame, input, &self.atlas, others.mobs.skins().1, scene.screen.map(|v| v as f32));
        if let Err(e) = self.entity_sets(gpu, cmd, terrain, others, &batches) {
            eprintln!("光影包：实体的贴图备不齐（{e}）");
        }
        self.source.values.step(&Scene { cloud_time: self.clouds.time(scene), ..scene.clone() });
        self.upload(dev, cmd, frame, scene, input.hand_proj);
        let clouds = self.clouds.prepare(gpu, cmd, frame, scene, self.source.properties.clouds);
        self.atlas.update(dev, cmd, terrain, &input.texture_updates);
        let Some(s) = &self.sized else { return };
        let plan = &self.source.plan;
        let fog = scene.fog_color;
        for (n, t) in &plan.targets {
            let first = self.fresh.then_some(t.first);
            if let Some(c) = first.or(t.clear) {
                s.color[n].iter().for_each(|i| clear(dev, cmd, i, c, fog));
            }
        }
        let fresh = std::mem::take(&mut self.fresh);
        self.store.clear(dev, cmd);
        barrier(dev, cmd);
        mark(1);

        let depth = terrain.depth_image();
        // 不透明的画之前没有这一帧的深度：清成最远
        transition(dev, cmd, &[(depth, DEPTH, vk::ImageLayout::UNDEFINED, DEPTH_READ)]);
        if fresh {
            self.stage(dev, cmd, frame, s, 6);
        }
        self.stage(dev, cmd, frame, s, 0);
        let on = ["sky", "sun", "moon", "stars"].map(|k| self.source.properties.flag(k, true));
        if let Some((sky, ..)) = self.sky.as_ref().filter(|_| on[0]) {
            self.draw_sky(dev, cmd, frame, s, &[sky.horizon(scene)], 0);
        }
        if plan.prepare_first {
            self.stage(dev, cmd, frame, s, 2);
        }
        if plan.shadow {
            self.shadow_pass(dev, cmd, frame, s, terrain, input, &batches);
        }
        if !plan.prepare_first {
            self.stage(dev, cmd, frame, s, 2);
        }

        if let Some((sky, ..)) = &self.sky {
            self.draw_sky(dev, cmd, frame, s, &sky.items(scene, self.source.directives.sun_path_rotation, on), 1);
        }

        let atlas = self.atlas.size;
        let depth_view = terrain.depth_view();
        // 开始渲染、绑好一种几何体的管线，画完收尾
        let swap = |g: Geometry, stage: i32, wipe: bool, set: vk::DescriptorSet, draw: &dyn Fn()| {
            let Some(d) = self.built.geometry.get(&g) else {
                // 没有程序也要把深度清掉
                if wipe {
                    self.begin(dev, cmd, &[], Some((depth_view, Some(0.0))), s.extent);
                    unsafe { dev.cmd_end_rendering(cmd) };
                }
                return;
            };
            let views: Vec<_> = d.writes.iter().map(|n| s.color[n][plan.flips(g).contains(n) as usize].write()).collect();
            self.begin(dev, cmd, &views, Some((depth_view, wipe.then_some(0.0))), s.extent);
            self.bind(dev, cmd, frame, &d.program, s.geometry_sets[&g], 0, Some(set));
            self.push(dev, cmd, &d.program, atlas, d.alpha, stage, 0, 0);
            draw();
            unsafe { dev.cmd_end_rendering(cmd) };
            barrier(dev, cmd);
        };
        // 远景画在自己的深度图上：水在 deferred 以后画，之前先抄一份
        let layers = vk::ImageSubresourceLayers::default().aspect_mask(DEPTH).layer_count(1);
        let extent = vk::Extent3D { width: s.extent.width, height: s.extent.height, depth: 1 };
        let whole = [vk::ImageCopy::default().src_subresource(layers).dst_subresource(layers).extent(extent)];
        let distant = |g: Geometry, stage: i32, set: vk::DescriptorSet, draw: &dyn Fn()| {
            let (Some(d), Some([zero, one])) = (self.built.geometry.get(&g), &s.distant) else { return };
            let water = g == Geometry::DhWater;
            transition(dev, cmd, &[(zero.handle, DEPTH, DEPTH_READ, DEPTH_WRITE)]);
            let views: Vec<_> = d.writes.iter().map(|n| s.color[n][plan.flips(g).contains(n) as usize].write()).collect();
            self.begin(dev, cmd, &views, Some((zero.view, (!water).then_some(0.0))), s.extent);
            self.bind(dev, cmd, frame, &d.program, s.geometry_sets[&g], DH_TRANSFORM, Some(set));
            self.push(dev, cmd, &d.program, atlas, d.alpha, stage, 0, if water { 2 } else { 1 });
            draw();
            unsafe { dev.cmd_end_rendering(cmd) };
            if water {
                transition(dev, cmd, &[(zero.handle, DEPTH, DEPTH_WRITE, DEPTH_READ)]);
            } else {
                let (src, dst) = (vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
                transition(dev, cmd, &[(zero.handle, DEPTH, DEPTH_WRITE, src), (one.handle, DEPTH, DEPTH_READ, dst)]);
                unsafe { dev.cmd_copy_image(cmd, zero.handle, src, one.handle, dst, &whole) };
                transition(dev, cmd, &[(zero.handle, DEPTH, src, DEPTH_READ), (one.handle, DEPTH, dst, DEPTH_READ)]);
            }
            barrier(dev, cmd);
        };
        let terrain_part = |part: Part, wipe: bool, set: vk::DescriptorSet, draw: &dyn Fn()| match part {
            Part::Distant => distant(Geometry::DhTerrain, 8, set, draw),
            Part::Solid => swap(Geometry::TerrainSolid, 8, wipe, set, draw),
            Part::Cutout => swap(Geometry::TerrainCutout, 10, wipe, set, draw),
            Part::Glass => swap(Geometry::Water, 17, wipe, set, draw),
        };
        terrain.record_frame(
            dev,
            cmd,
            frame,
            Default::default(),
            s.extent,
            input,
            Some(Take { draw: &terrain_part, projection: self.source.values.matrices().projection }),
            |k| mark(2 + k),
        );
        // 哪些在 deferred 之前、哪些在之后，照包说的
        let (after, before): (Vec<Geometry>, Vec<Geometry>) = {
            use Geometry::*;
            [Entities, Block, EntitiesTranslucent, BlockTranslucent, Particles, ParticlesTranslucent, DamagedBlock, Line].into_iter().partition(|g| plan.late.contains(g))
        };
        self.draw_entities(dev, cmd, frame, s, terrain, &batches, &before);
        mark(5);

        // depthtex1、depthtex2：半透明之前、手之前的深度；画面中心的深度也在这时取
        let (src, dst) = (vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
        let copies = |from, to| s.depth.each_ref().map(|d| (d.handle, DEPTH, from, to));
        transition(dev, cmd, &[[(depth, DEPTH, DEPTH_WRITE, src)].as_slice(), &copies(DEPTH_READ, dst)].concat());
        let middle = vk::BufferImageCopy::default()
            .buffer_offset(frame as u64 * 4)
            .image_subresource(layers)
            .image_offset(vk::Offset3D { x: extent.width as i32 / 2, y: extent.height as i32 / 2, z: 0 })
            .image_extent(vk::Extent3D { width: 1, height: 1, depth: 1 });
        unsafe {
            dev.cmd_copy_image(cmd, depth, src, s.depth[1].handle, dst, &whole);
            dev.cmd_copy_image_to_buffer(cmd, depth, src, self.center.0.handle, &[middle]);
            // depthtex1 里有手，depthtex2 里没有
            if batches.iter().any(|b| b.geometry == Geometry::Hand) {
                transition(dev, cmd, &[(depth, DEPTH, src, DEPTH_WRITE)]);
                self.draw_entities(dev, cmd, frame, s, terrain, &batches, &[Geometry::Hand]);
                transition(dev, cmd, &[(depth, DEPTH, DEPTH_WRITE, src)]);
            }
            dev.cmd_copy_image(cmd, depth, src, s.depth[0].handle, dst, &whole);
        }
        transition(dev, cmd, &[[(depth, DEPTH, src, DEPTH_READ)].as_slice(), &copies(dst, DEPTH_READ)].concat());

        self.stage(dev, cmd, frame, s, 3);
        if s.distant.is_some() {
            terrain.record_distant(dev, cmd, frame, &|_, _, set, draw| distant(Geometry::DhWater, 17, set, draw));
        }
        {
            use Geometry::*;
            transition(dev, cmd, &[(depth, DEPTH, DEPTH_READ, DEPTH_WRITE)]);
            // 先后照 26.3 LevelRenderer.executeClassicTransparency
            self.draw_entities(dev, cmd, frame, s, terrain, &batches, &after);
            terrain.record_glass(dev, cmd, frame, input, Some(&terrain_part));
            if let Some(at) = clouds {
                self.draw_clouds(dev, cmd, frame, s, terrain, scene.cloud_color, at);
            }
            self.draw_entities(dev, cmd, frame, s, terrain, &batches, &[Weather, HandWater]);
            transition(dev, cmd, &[(depth, DEPTH, DEPTH_WRITE, DEPTH_READ)]);
        }
        mark(6);
        self.stage(dev, cmd, frame, s, 4);
        self.stage(dev, cmd, frame, s, 5);

        // 贴到引擎的画面上，翻过来
        self.begin(dev, cmd, &[target], None, s.extent);
        unsafe {
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.blit.pipeline);
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.blit.layout, 0, &[s.blit_set], &[]);
            dev.cmd_draw(cmd, 3, 1, 0, 0);
            dev.cmd_end_rendering(cmd);
        }
        for n in &plan.swaps {
            copy(dev, cmd, &s.color[n][1], &s.color[n][0]);
        }
        barrier(dev, cmd);
        mark(7);
    }

    /// 新出现的"程序 × 贴图"配好描述符集；引擎的皮肤第一次用到时抄一份。
    fn entity_sets(&mut self, gpu: &Gpu, cmd: vk::CommandBuffer, terrain: &Terrain, others: Others, batches: &[entity::Batch]) -> R<()> {
        use entity::Skin;
        let dev = &gpu.device;
        // 皮肤大图改过：抄来的那份跟着换
        if let Some((image, extent, version)) = others.entities.map(|e| e.skin())
            && version != self.player_version
        {
            self.player_version = version;
            if let Some(to) = self.skins.get(&Skin::Player) {
                barrier(dev, cmd);
                copy_skin(dev, cmd, (image, extent), (to.handle, GENERAL));
            }
        }
        let Some(mut s) = self.sized.take() else { return Ok(()) };
        let mut each = |b: &entity::Batch| -> R<()> {
            let key = (b.geometry, b.skin);
            if s.entity_sets.contains_key(&key) || s.entity_sets.len() >= ENTITY_SETS as usize {
                return Ok(());
            }
            let Some(d) = self.built.geometry.get(&b.geometry) else { return Ok(()) };
            let from = match b.skin {
                Skin::Player => others.entities.map(|e| (e.skin().0, e.skin().1)),
                Skin::Mobs => {
                    let (image, k) = others.mobs.skins();
                    Some((image, vk::Extent2D { width: (1.0 / k[0]).round() as u32, height: (1.0 / k[1]).round() as u32 }))
                }
                Skin::Model(id) => others.models.texture(id).map(|t| (t.handle, t.extent)),
                Skin::Atlas | Skin::Gui => None,
            };
            let view = match b.skin {
                Skin::Atlas => None,
                Skin::Gui => Some(others.gui),
                _ => {
                    // 贴图还没传上来，下一帧再说
                    let Some((image, extent)) = from else { return Ok(()) };
                    if !self.skins.contains_key(&b.skin) {
                        let usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
                        let to = Image::new(gpu, extent, vk::Format::R8G8B8A8_UNORM, usage, COLOR, 1)?;
                        copy_skin(dev, cmd, (image, extent), (to.handle, vk::ImageLayout::UNDEFINED));
                        self.skins.insert(b.skin, to);
                    }
                    Some(self.skins[&b.skin].view)
                }
            };
            let info = vk::DescriptorSetAllocateInfo::default().descriptor_pool(s.entity_pool);
            let set = unsafe { dev.allocate_descriptor_sets(&info.set_layouts(&[d.program.set_layout]))?[0] };
            self.fill(dev, &s, terrain, set, &d.program, For::Geometry(b.geometry), view);
            s.entity_sets.insert(key, set);
            Ok(())
        };
        let done = batches.iter().try_for_each(&mut each);
        self.sized = Some(s);
        done
    }

    /// 画指定的几类实体，按给的次序。深度图要已经是附件布局。
    #[allow(clippy::too_many_arguments)]
    fn draw_entities(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, s: &Sized, terrain: &Terrain, batches: &[entity::Batch], kinds: &[Geometry]) {
        use Geometry::*;
        let plan = &self.source.plan;
        for &g in kinds {
            let list: Vec<_> = batches.iter().filter_map(|b| Some((b, *s.entity_sets.get(&(g, b.skin)).filter(|_| b.geometry == g)?))).collect();
            let Some(d) = self.built.geometry.get(&g).filter(|_| !list.is_empty()) else { continue };
            let shadow = g.is_shadow();
            let flipped = plan.flips(g);
            let views: Vec<_> = d.writes.iter().map(|n| if shadow { self.shadow.color[n][0].write() } else { s.color[n][flipped.contains(n) as usize].write() }).collect();
            let (depth, extent) = if shadow { (self.shadow.depth[0].view, self.shadow.depth[0].extent) } else { (terrain.depth_view(), s.extent) };
            let stage = match g {
                Block | BlockTranslucent | ShadowBlock => 12,
                DamagedBlock => 13,
                Line => 14,
                Particles | ParticlesTranslucent => 19,
                Weather => 21,
                Hand => 16,
                HandWater => 23,
                _ => 11,
            };
            self.begin(dev, cmd, &views, Some((depth, None)), extent);
            for (b, set) in list {
                let transform = match (shadow, b.hand, b.source) {
                    (true, ..) => 1,
                    (_, false, _) => 0,
                    (_, true, entity::Source::Vertices(..)) => HAND_TRANSFORM,
                    (_, true, entity::Source::Quads(..)) => HAND_TRANSFORM + 1,
                };
                self.bind(dev, cmd, frame, &d.program, set, transform, None);
                let size = if b.skin == entity::Skin::Atlas { self.atlas.size } else { [0; 2] };
                self.push(dev, cmd, &d.program, size, d.alpha, stage, entity::id(&self.source.ids.entities, b.name), 0);
                self.entities.draw(dev, cmd, terrain.index_buffer(), (self.quad.handle, CONSTANT_AT), b.source);
            }
            unsafe { dev.cmd_end_rendering(cmd) };
            barrier(dev, cmd);
        }
    }

    /// 天空的顶点缓冲，视距变了重做。
    fn sky_buffer(&mut self, gpu: &Gpu, far: f32) {
        if self.sky.as_ref().is_some_and(|s| s.2 == far) || self.built.sky_draws.iter().all(|d| d.is_none()) {
            return;
        }
        let sky = sky::build(far, &self.source.stars);
        let bytes = floats(sky.vertices.iter().copied());
        // 视距只在暂停菜单里改，等显卡画完不要紧
        if let Some((_, old, _)) = self.sky.take() {
            unsafe { gpu.device.device_wait_idle().ok() };
            old.destroy(gpu);
        }
        match Buffer::new(gpu, bytes.len() as u64, vk::BufferUsageFlags::VERTEX_BUFFER, Location::Upload) {
            Ok(b) => {
                b.write(0, &bytes);
                self.sky = Some((sky, b, far));
            }
            Err(e) => eprintln!("光影包：天空的顶点缓冲建不了（{e}），不画天空"),
        }
    }

    /// `first`：这几次绘制用的变换从 [`SKY_TRANSFORM`] 起的第几个开始。
    fn draw_sky(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, s: &Sized, items: &[sky::Item], first: u64) {
        let Some((_, buffer, _)) = &self.sky else { return };
        for (i, item) in items.iter().enumerate() {
            let Some(d) = &self.built.sky_draws[item.kind as usize] else { continue };
            let g = if item.kind == sky::Kind::Celestial { Geometry::SkyTextured } else { Geometry::SkyBasic };
            let transform = SKY_TRANSFORM + first + i as u64;
            let block = transform_block(item.view, self.source.values.matrices().projection, Mat4::IDENTITY, item.color);
            self.transforms.write((frame as u64 * TRANSFORMS + transform) * TRANSFORM_STRIDE, &block);
            let views: Vec<_> = d.writes.iter().map(|n| s.color[n][self.source.plan.opaque.contains(n) as usize].write()).collect();
            self.begin(dev, cmd, &views, None, s.extent);
            self.bind(dev, cmd, frame, &d.program, s.geometry_sets[&g], transform, None);
            self.push(dev, cmd, &d.program, [0; 2], d.alpha, item.stage, 0, 0);
            unsafe {
                dev.cmd_bind_vertex_buffers(cmd, 0, &[buffer.handle, self.quad.handle], &[0, CONSTANT_AT]);
                dev.cmd_draw(cmd, item.vertices.len() as u32, 1, item.vertices.start, 0);
                dev.cmd_end_rendering(cmd);
            }
            barrier(dev, cmd);
        }
    }

    /// `at`：[`clouds::Clouds::prepare`] 给的。深度图要已经是附件布局。
    #[allow(clippy::too_many_arguments)]
    fn draw_clouds(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, s: &Sized, terrain: &Terrain, color: [f32; 4], at: [f32; 3]) {
        let g = Geometry::Clouds;
        let Some(d) = self.built.geometry.get(&g) else { return };
        let m = self.source.values.matrices();
        let block = transform_block_at(m.view, m.projection, Mat4::IDENTITY, color, at);
        self.transforms.write((frame as u64 * TRANSFORMS + CLOUD_TRANSFORM) * TRANSFORM_STRIDE, &block);
        let flipped = self.source.plan.flips(g);
        let views: Vec<_> = d.writes.iter().map(|n| s.color[n][flipped.contains(n) as usize].write()).collect();
        self.begin(dev, cmd, &views, Some((terrain.depth_view(), None)), s.extent);
        self.bind(dev, cmd, frame, &d.program, s.geometry_sets[&g], CLOUD_TRANSFORM, None);
        self.push(dev, cmd, &d.program, [0; 2], d.alpha, 20, 0, 0);
        self.clouds.draw(dev, cmd, terrain.index_buffer(), (self.quad.handle, CONSTANT_AT));
        unsafe { dev.cmd_end_rendering(cmd) };
        barrier(dev, cmd);
    }

    #[allow(clippy::too_many_arguments)]
    /// 阴影这一遍（ShadowRenderer.java）：不透明的画进 shadowtex0，抄到 shadowtex1，再画半透明的，最后 shadowcomp。
    fn shadow_pass(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, s: &Sized, terrain: &Terrain, input: &FrameInput, batches: &[entity::Batch]) {
        let plan = &self.source.plan;
        let (d, props) = (&self.source.directives.shadow, &self.source.properties);
        let Some(cull) = &self.shadow.cull else { return };
        let m = self.source.values.matrices();
        let far = if d.distance_render_mul < 0.0 { -1.0 } else { d.distance * d.distance_render_mul };
        let distant = self.built.geometry.contains_key(&Geometry::DhShadow);
        cull.record(dev, cmd, frame, terrain, &input.camera, m.shadow_projection * m.shadow_view, far, distant);
        self.stage(dev, cmd, frame, s, 7);
        for (n, t) in &plan.shadow_targets {
            if let Some(c) = t.clear {
                self.shadow.color[n].iter().for_each(|i| clear(dev, cmd, i, c, [0.0; 3]));
            }
        }
        let [zero, one] = self.shadow.depth.each_ref().map(|i| i.handle);
        transition(dev, cmd, &[(zero, DEPTH, vk::ImageLayout::UNDEFINED, DEPTH_WRITE)]);
        let extent = self.shadow.depth[0].extent;
        self.begin(dev, cmd, &[], Some((self.shadow.depth[0].view, Some(1.0))), extent);
        unsafe { dev.cmd_end_rendering(cmd) };
        let draw = |g: Geometry, stage: i32, set: vk::DescriptorSet, draw: &dyn Fn()| {
            let Some(p) = self.built.geometry.get(&g) else { return };
            let views: Vec<_> = p.writes.iter().map(|n| self.shadow.color[n][0].write()).collect();
            self.begin(dev, cmd, &views, Some((self.shadow.depth[0].view, None)), extent);
            self.bind(dev, cmd, frame, &p.program, s.geometry_sets[&g], 1, Some(set));
            self.push(dev, cmd, &p.program, self.atlas.size, p.alpha, stage, 0, 0);
            draw();
            unsafe { dev.cmd_end_rendering(cmd) };
            barrier(dev, cmd);
        };
        if distant {
            draw(Geometry::DhShadow, 8, terrain.frame_set(frame), &|| cull.draw(dev, cmd, terrain.index_buffer(), 2));
        }
        if props.flag("shadowTerrain", true) {
            for (list, g, stage) in [(0, Geometry::ShadowSolid, 8), (1, Geometry::ShadowCutout, 10)] {
                draw(g, stage, terrain.frame_set(frame), &|| cull.draw(dev, cmd, terrain.index_buffer(), list));
            }
        }
        if props.flag("shadowEntities", true) {
            self.draw_entities(dev, cmd, frame, s, terrain, batches, &[Geometry::ShadowEntities]);
        }
        if props.flag("shadowBlockEntities", true) {
            self.draw_entities(dev, cmd, frame, s, terrain, batches, &[Geometry::ShadowBlock]);
        }
        let (src, dst) = (vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
        transition(dev, cmd, &[(zero, DEPTH, DEPTH_WRITE, src), (one, DEPTH, vk::ImageLayout::UNDEFINED, dst)]);
        let layers = vk::ImageSubresourceLayers::default().aspect_mask(DEPTH).layer_count(1);
        let whole = vk::ImageCopy::default().src_subresource(layers).dst_subresource(layers).extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 });
        unsafe { dev.cmd_copy_image(cmd, zero, src, one, dst, &[whole]) };
        transition(dev, cmd, &[(zero, DEPTH, src, DEPTH_WRITE), (one, DEPTH, dst, DEPTH_READ)]);
        if props.flag("shadowTranslucent", true) && !input.glass_sections.is_empty() {
            terrain.record_glass(dev, cmd, frame, input, Some(&|_, _, set, run| draw(Geometry::ShadowWater, 17, set, run)));
        }
        transition(dev, cmd, &[(zero, DEPTH, DEPTH_WRITE, DEPTH_READ)]);
        for (n, c) in &self.shadow.color {
            if d.color.get(*n as usize).is_some_and(|c| c.mipmap) {
                mipmaps(dev, cmd, &c[0]);
            }
        }
        self.stage(dev, cmd, frame, s, 1);
        for n in &plan.shadow_swaps {
            copy(dev, cmd, &self.shadow.color[n][1], &self.shadow.color[n][0]);
        }
        barrier(dev, cmd);
    }

    /// 这一帧的 uniform、光照图、中心深度。
    fn upload(&mut self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, scene: &Scene, hand: Mat4) {
        let values = &self.source.values;
        self.frame_buffer.write(frame as u64 * self.frame_stride, &values.block(&self.source.translated.frame));
        let m = values.matrices();
        let id = Mat4::IDENTITY;
        for (i, (view, projection)) in [(m.view, m.projection), (m.shadow_view, m.shadow_projection), (id, id)].into_iter().enumerate() {
            let at = (frame as u64 * TRANSFORMS + i as u64) * TRANSFORM_STRIDE;
            self.transforms.write(at, &transform_block(view, projection, id, [1.0; 4]));
        }
        // 手用自己的视野；深度压到八分之一，免得插进墙里（HandRenderer.java）
        let mut lens = m.projection;
        (lens.x_axis.x, lens.y_axis.y) = (hand.x_axis.x, hand.y_axis.y);
        let lens = Mat4::from_scale(glam::Vec3::new(1.0, 1.0, 0.125)) * lens;
        for (i, view) in [id, m.view].into_iter().enumerate() {
            let at = (frame as u64 * TRANSFORMS + HAND_TRANSFORM + i as u64) * TRANSFORM_STRIDE;
            self.transforms.write(at, &transform_block(view, lens, id, [1.0; 4]));
        }
        self.transforms.write((frame as u64 * TRANSFORMS + DH_TRANSFORM) * TRANSFORM_STRIDE, &transform_block(m.view, m.dh_projection, id, [1.0; 4]));
        self.light_staging.write(frame as u64 * 1024, &scene.light.texture(scene.night_vision, scene.brightness));

        // 上一次用这组资源的那一帧已经画完，读它的中心深度（CenterDepthSampler.java）
        let raw = 1.0 - self.center.0.read::<f32>(frame as u64 * 4);
        let old = self.center.1.unwrap_or(raw);
        let half = self.source.directives.center_depth_half_life * 0.1;
        let k = if half > 0.0 { 1.0 - (-scene.dt * std::f32::consts::LN_2 / half).exp() } else { 1.0 };
        let now = old + (raw - old) * k;
        self.center.1 = Some(now);
        let color = vk::ClearColorValue { float32: [now, 0.0, 0.0, 1.0] };
        let sub = vk::ImageSubresourceLayers::default().aspect_mask(COLOR).layer_count(1);
        let region = vk::BufferImageCopy::default()
            .buffer_offset(frame as u64 * 1024)
            .image_subresource(sub)
            .image_extent(vk::Extent3D { width: 16, height: 16, depth: 1 });
        barrier(dev, cmd);
        unsafe {
            dev.cmd_clear_color_image(cmd, self.center.2.handle(), GENERAL, &color, &[build::range(COLOR)]);
            dev.cmd_copy_buffer_to_image(cmd, self.light_staging.handle, self.light.handle(), GENERAL, &[region]);
        }
    }

    /// 跑一个阶段的全部全屏程序；`k` 是在 [`PackRenderer::ends`] 里的下标。
    fn stage(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, s: &Sized, k: usize) {
        let from = if k == 0 { 0 } else { self.built.ends[k - 1] };
        for i in from..self.built.ends[k] {
            if k < 6 && self.peek.is_some_and(|(_, at)| at.is_some_and(|at| i > at)) {
                return;
            }
            let p = &self.built.passes[i];
            // 组数按画面算；阴影的按阴影图，setup 的按 1×1（IrisRenderingPipeline.java）
            let whole = match k {
                1 | 7 => [self.shadow.depth[0].extent.width; 2],
                6 => [1; 2],
                _ => [s.extent.width, s.extent.height],
            };
            for ((key, c), set) in p.computes.iter().zip(&s.pass_sets[i].1) {
                let [x, y, z] = self.compute(key).dispatch(whole);
                let point = vk::PipelineBindPoint::COMPUTE;
                let offset = ((frame as u64 * TRANSFORMS + 2) * TRANSFORM_STRIDE) as u32;
                unsafe {
                    dev.cmd_bind_pipeline(cmd, point, c.pipeline);
                    dev.cmd_bind_descriptor_sets(cmd, point, c.layout, 0, &[self.frame_sets[frame], *set], &[offset]);
                    dev.cmd_push_constants(cmd, c.layout, vk::ShaderStageFlags::COMPUTE, 0, &[0; PUSH_BYTES as usize]);
                    dev.cmd_dispatch(cmd, x.min(self.most_groups[0]), y.min(self.most_groups[1]), z.min(self.most_groups[2]));
                }
                barrier(dev, cmd);
            }
            let Some(program) = &p.program else { continue };
            let color = if k == 1 { &self.shadow.color } else { &s.color };
            for n in &p.pass.mipmaps {
                if let Some(c) = color.get(n) {
                    mipmaps(dev, cmd, &c[p.pass.reads.contains(n) as usize]);
                }
            }
            let list: Vec<&Color> = if k == 5 { vec![&s.output] } else { p.pass.writes.iter().map(|w| &color[&w.target][w.alt as usize]).collect() };
            let size = list.first().map_or(s.extent, |c| c.image.extent);
            let views: Vec<_> = list.iter().map(|c| c.write()).collect();
            self.begin(dev, cmd, &views, None, size);
            let [scale, x, y] = p.pass.viewport;
            let (w, h) = (size.width as f32, size.height as f32);
            let view = vk::Viewport { x: w * x, y: h * y, width: w * scale, height: h * scale, min_depth: 0.0, max_depth: 1.0 };
            unsafe {
                dev.cmd_set_viewport(cmd, 0, &[view]);
                self.bind(dev, cmd, frame, program, s.pass_sets[i].0, 2, None);
                self.push(dev, cmd, program, [0; 2], 0.0, 0, 0, 0);
                dev.cmd_bind_vertex_buffers(cmd, 0, &[self.quad.handle; 2], &[0, CONSTANT_AT]);
                dev.cmd_draw(cmd, 6, 1, 0, 0);
                dev.cmd_end_rendering(cmd);
            }
            barrier(dev, cmd);
        }
    }

    /// 深度给 (视图, 清成多少)。
    fn begin(&self, dev: &ash::Device, cmd: vk::CommandBuffer, color: &[vk::ImageView], depth: Option<(vk::ImageView, Option<f32>)>, extent: vk::Extent2D) {
        let c: Vec<_> = color
            .iter()
            .map(|v| vk::RenderingAttachmentInfo::default().image_view(*v).image_layout(GENERAL).load_op(vk::AttachmentLoadOp::LOAD).store_op(vk::AttachmentStoreOp::STORE))
            .collect();
        let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
        let mut info = vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&c);
        let d = depth.map(|(view, wipe)| {
            vk::RenderingAttachmentInfo::default()
                .image_view(view)
                .image_layout(DEPTH_WRITE)
                .load_op(if wipe.is_some() { vk::AttachmentLoadOp::CLEAR } else { vk::AttachmentLoadOp::LOAD })
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: wipe.unwrap_or(0.0), stencil: 0 } })
        });
        if let Some(d) = &d {
            info = info.depth_attachment(d);
        }
        let view = vk::Viewport { x: 0.0, y: 0.0, width: extent.width as f32, height: extent.height as f32, min_depth: 0.0, max_depth: 1.0 };
        unsafe {
            dev.cmd_begin_rendering(cmd, &info);
            dev.cmd_set_viewport(cmd, 0, &[view]);
            dev.cmd_set_scissor(cmd, 0, &[area]);
        }
    }

    /// `transform`：0 主画面、1 阴影、2 单位阵。
    #[allow(clippy::too_many_arguments)]
    fn bind(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, p: &Program, set: vk::DescriptorSet, transform: u64, terrain: Option<vk::DescriptorSet>) {
        let point = vk::PipelineBindPoint::GRAPHICS;
        let offset = ((frame as u64 * TRANSFORMS + transform) * TRANSFORM_STRIDE) as u32;
        unsafe {
            dev.cmd_bind_pipeline(cmd, point, p.pipeline);
            dev.cmd_bind_descriptor_sets(cmd, point, p.layout, 0, &[self.frame_sets[frame], set], &[offset]);
            if let Some(t) = terrain {
                dev.cmd_bind_descriptor_sets(cmd, point, p.layout, 2, &[t, self.table_set], &[]);
            }
        }
    }

    /// 排法见 shaderpack::translate::push_layout。`part`：远景画哪些，0 都画、1 不画水、2 只画水。
    #[allow(clippy::too_many_arguments)]
    fn push(&self, dev: &ash::Device, cmd: vk::CommandBuffer, p: &Program, atlas: [u32; 2], alpha: f32, stage: i32, entity: i32, part: u32) {
        let mut b = Vec::with_capacity(PUSH_BYTES as usize);
        for w in [atlas[0], atlas[1], entity as u32, alpha.to_bits(), stage as u32, 0, 0, part] {
            b.extend(w.to_le_bytes());
        }
        b.resize(PUSH_BYTES as usize, 0);
        unsafe { dev.cmd_push_constants(cmd, p.layout, vk::ShaderStageFlags::ALL_GRAPHICS, 0, &b) };
    }

    pub fn destroy(&mut self, gpu: &Gpu) {
        if let Some(s) = self.sized.take() {
            s.destroy(gpu);
        }
        self.built.destroy(&gpu.device);
        if let Some((_, b, _)) = self.sky.take() {
            b.destroy(gpu);
        }
        for b in [&self.frame_buffer, &self.transforms, &self.quad, &self.table, &self.light_staging, &self.center.0] {
            b.destroy(gpu);
        }
        for t in self.blanks.values().chain([&self.white, &self.flat_normal, &self.noise, &self.light, &self.center.2, &self.celestial, &self.overlay]) {
            t.destroy(gpu);
        }
        self.atlas.destroy(gpu);
        self.store.destroy(gpu);
        self.custom.iter().flatten().for_each(|t| t.destroy(gpu));
        self.entities.destroy(gpu);
        self.clouds.destroy(gpu);
        self.skins.values().for_each(|s| s.destroy(gpu));
        self.shadow.color.values().flatten().for_each(|c| c.destroy(gpu));
        self.shadow.depth.iter().for_each(|d| d.destroy(gpu));
        if let Some(c) = &self.shadow.cull {
            c.destroy(gpu);
        }
        unsafe {
            let dev = &gpu.device;
            self.samplers.values().for_each(|s| dev.destroy_sampler(*s, None));
            dev.destroy_descriptor_pool(self.pool, None);
            dev.destroy_pipeline(self.blit.pipeline, None);
            dev.destroy_pipeline_layout(self.blit.layout, None);
            dev.destroy_descriptor_set_layout(self.blit.set_layout, None);
        }
    }
}

impl PackSource {
    /// 几何体程序写哪几个目标。
    fn draw_buffers(&self, path: &str) -> Vec<u32> {
        self.plan.buffers.get(path).cloned().unwrap_or_default()
    }
}

impl Sized {
    fn destroy(&self, gpu: &Gpu) {
        self.color.values().flatten().chain([&self.output]).for_each(|c| c.destroy(gpu));
        self.depth.iter().chain(self.distant.iter().flatten()).for_each(|d| d.destroy(gpu));
        unsafe {
            gpu.device.destroy_descriptor_pool(self.pool, None);
            gpu.device.destroy_descriptor_pool(self.entity_pool, None);
        }
    }
}

impl Blit {
    fn new(gpu: &Gpu, peek: bool) -> R<Blit> {
        let dev = &gpu.device;
        let b = |n| vk::DescriptorSetLayoutBinding::default().binding(n).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).descriptor_count(1).stage_flags(vk::ShaderStageFlags::FRAGMENT);
        unsafe {
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&[b(0), b(1)]), None)?;
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]), None)?;
            let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/pack_blit.spv"))[..])).expect("SPIR-V");
            let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let pipeline = crate::fullscreen_pipeline(gpu, module, if peek { c"fs_peek" } else { c"fs_main" }, layout, crate::post::HDR_FORMAT);
            dev.destroy_shader_module(module, None);
            Ok(Blit { pipeline: pipeline?, layout, set_layout })
        }
    }
}

fn clear(dev: &ash::Device, cmd: vk::CommandBuffer, c: &Color, to: Clear, fog: [f32; 3]) {
    let v = match to {
        Clear::Fog => [fog[0], fog[1], fog[2], 1.0],
        Clear::Color(v) => v,
    };
    let value = match c.format.kind {
        SamplerKind::Int => vk::ClearColorValue { int32: v.map(|x| x as i32) },
        SamplerKind::Uint => vk::ClearColorValue { uint32: v.map(|x| x as u32) },
        _ => vk::ClearColorValue { float32: v },
    };
    unsafe { dev.cmd_clear_color_image(cmd, c.image.handle, GENERAL, &value, &[build::range(COLOR)]) };
}

fn copy(dev: &ash::Device, cmd: vk::CommandBuffer, from: &Color, to: &Color) {
    let layers = vk::ImageSubresourceLayers::default().aspect_mask(COLOR).layer_count(1);
    let e = from.image.extent;
    let region = [vk::ImageCopy::default().src_subresource(layers).dst_subresource(layers).extent(vk::Extent3D { width: e.width, height: e.height, depth: 1 })];
    unsafe { dev.cmd_copy_image(cmd, from.image.handle, GENERAL, to.image.handle, GENERAL, &region) };
}

/// 从第 0 级逐级缩小。
fn mipmaps(dev: &ash::Device, cmd: vk::CommandBuffer, c: &Color) {
    let e = c.image.extent;
    let corner = |m: u32| [vk::Offset3D::default(), vk::Offset3D { x: (e.width >> m).max(1) as i32, y: (e.height >> m).max(1) as i32, z: 1 }];
    let layers = |m| vk::ImageSubresourceLayers::default().aspect_mask(COLOR).mip_level(m).layer_count(1);
    let filter = if c.format.kind == SamplerKind::Float { vk::Filter::LINEAR } else { vk::Filter::NEAREST };
    for m in 1..c.image.mips {
        let r = [vk::ImageBlit::default().src_subresource(layers(m - 1)).src_offsets(corner(m - 1)).dst_subresource(layers(m)).dst_offsets(corner(m))];
        unsafe { dev.cmd_blit_image(cmd, c.image.handle, GENERAL, c.image.handle, GENERAL, &r, filter) };
        barrier(dev, cmd);
    }
}

/// 包没给 noisetex 时的随机噪声（NativeImageBackedNoiseTexture.java：Random(0) 逐点取，alpha 不透明）。
fn noise(n: u32) -> Vec<u8> {
    // java.util.Random，种子 0
    let mut seed: u64 = 0x5_DEEC_E66D;
    let mut next = || {
        seed = seed.wrapping_mul(0x5_DEEC_E66D).wrapping_add(0xB) & ((1 << 48) - 1);
        (seed >> 16) as u32
    };
    (0..n * n).flat_map(|_| (next() | 0xff00_0000).to_le_bytes()).collect()
}

/// 把引擎的一张贴图抄进光影包用的那一份。
fn copy_skin(dev: &ash::Device, cmd: vk::CommandBuffer, (image, extent): (vk::Image, vk::Extent2D), (to, was): (vk::Image, vk::ImageLayout)) {
    let (read, src) = (vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::ImageLayout::TRANSFER_SRC_OPTIMAL);
    transition(dev, cmd, &[(image, COLOR, read, src), (to, COLOR, was, GENERAL)]);
    let layers = vk::ImageSubresourceLayers::default().aspect_mask(COLOR).layer_count(1);
    let whole = vk::ImageCopy::default().src_subresource(layers).dst_subresource(layers).extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 });
    unsafe { dev.cmd_copy_image(cmd, image, src, to, GENERAL, &[whole]) };
    transition(dev, cmd, &[(image, COLOR, src, read)]);
    barrier(dev, cmd);
}
