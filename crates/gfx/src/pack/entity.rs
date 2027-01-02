//! 实体、方块实体、掉落物、粒子、手：换成光影包要的顶点格式，按程序和贴图分批。
//!
//! 引擎有两种来源：CPU 每帧算好的三角形（[`EntityVertex`]），和显卡上的"模型 + 骨头 + 实例"（生物、枪械之类）。
//! 前一种在 CPU 上换格式，后一种用计算着色器展开（pack_skin.wgsl），两种出来的顶点一样。

use super::atlas::Atlas;
use super::build::{R, barrier};
use crate::context::Gpu;
use crate::entity::EntityVertex;
use crate::mem::{Buffer, Location};
use ash::vk;
use glam::{Mat4, Vec2, Vec3};
use shaderpack::plan::Geometry;
use std::collections::BTreeMap;

const FRAMES: usize = crate::FRAMES_IN_FLIGHT;
pub const STRIDE: u32 = 48;
pub const LAYOUT: [(&str, vk::Format, u32); 8] = [
    ("iris_Position", vk::Format::R32G32B32_SFLOAT, 0),
    ("iris_Color", vk::Format::R8G8B8A8_UNORM, 12),
    ("iris_UV0", vk::Format::R32G32_SFLOAT, 16),
    ("iris_UV1", vk::Format::R16G16_SINT, 24),
    ("iris_UV2", vk::Format::R16G16_SINT, 28),
    ("iris_Normal", vk::Format::R8G8B8A8_SNORM, 32),
    ("at_tangent", vk::Format::R8G8B8A8_SNORM, 36),
    ("mc_midTexCoord", vk::Format::R32G32_SFLOAT, 40),
];
/// CPU 那一种一帧最多多少个顶点，和 EntityRenderer 一样。
const MAX_VERTICES: usize = 262_144;
/// 展开的一帧最多多少个四边形。
const MAX_QUADS: u32 = 160_000;

/// 用哪张贴图。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Skin {
    /// 玩家皮肤
    Player,
    /// 光影包的方块图集
    Atlas,
    /// 界面图集（告示牌的字）
    Gui,
    /// 生物的皮肤图集
    Mobs,
    /// 枪械之类模型自己的贴图
    Model(u32),
}

/// 一批：从哪个缓冲画、第几个起、几个。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// CPU 的顶点
    Vertices(u32, u32),
    /// 展开的四边形
    Quads(u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Batch {
    pub geometry: Geometry,
    pub skin: Skin,
    /// 哪种实体（模型名）；不知道的留空
    pub name: &'static str,
    /// 第一人称的手，用自己的投影
    pub hand: bool,
    pub source: Source,
}

fn snorm(v: [f32; 4]) -> u32 {
    u32::from_le_bytes(v.map(|x| (x.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8))
}

/// 引擎顶点的贴图坐标 → 图集里的坐标（见 atlas.rs 的排法）。
fn atlas_uv(header: &[u32; 16], kind: u32, layer: u32, uv: [f32; 2]) -> [f32; 2] {
    let cols = header[0];
    let (cell, edge, q) = match kind {
        // 纯白：白格的正中
        4 => ([header[6] % cols, header[6] / cols], 16.0, [0.5; 2]),
        2 | 5 | 6 => ([layer % (cols / 4) * 4, header[3] + layer / (cols / 4) * 4], 64.0, uv),
        _ => ([layer % cols, layer / cols], 16.0, uv),
    };
    std::array::from_fn(|i| (cell[i] as f32 * 16.0 + q[i] * edge) / header[1 + i] as f32)
}

/// 实体的编号。模型名后面可以多几节（`sheep_wool`），一节一节去掉再找；没写到的是 -1（IdMap.java）。
pub fn id(ids: &BTreeMap<String, i32>, name: &str) -> i32 {
    let mut name = name;
    loop {
        if let Some(id) = ids.get(&format!("minecraft:{name}")) {
            return *id;
        }
        match name.rsplit_once('_') {
            Some((shorter, _)) => name = shorter,
            None => return -1,
        }
    }
}

/// 归哪个程序、哪张贴图；`None` 是光影包里不画的。
fn sort(v: &EntityVertex, translucent: bool) -> Option<(Geometry, Skin, bool)> {
    use Geometry::*;
    let skin = match v.info[0] {
        0 => Skin::Player,
        3 => Skin::Gui,
        _ => Skin::Atlas,
    };
    let pick = |a, b| if translucent { b } else { a };
    let g = match (v.info[3], v.info[2] & 255) {
        (1, _) => pick(Hand, HandWater),
        // 投影仪的投影要盖在最前面，光影包里没有对应的程序
        (2.., _) => return None,
        (_, 2 | 6 | 7) => pick(Particles, ParticlesTranslucent),
        (_, 5) => Weather,
        (_, 3) => pick(Block, BlockTranslucent),
        _ => pick(Entities, EntitiesTranslucent),
    };
    Some((g, skin, v.info[3] == 1))
}

/// 三角形换格式，按 [`sort`] 分好。
fn convert(list: &[EntityVertex], translucent: bool, header: &[u32; 16], view: Mat4, out: &mut BTreeMap<(Geometry, Skin, bool), Vec<u32>>) {
    for tri in list.chunks_exact(3) {
        let Some(key) = sort(&tri[0], translucent) else { continue };
        let uv: [[f32; 2]; 3] = std::array::from_fn(|i| if key.1 == Skin::Atlas { atlas_uv(header, tri[i].info[0], tri[i].info[1], tri[i].uv) } else { tri[i].uv });
        let p = [0, 1, 2].map(|i| Vec3::from(tri[i].pos));
        let u = uv.map(Vec2::from);
        let (e1, e2, d1, d2) = (p[1] - p[0], p[2] - p[0], u[1] - u[0], u[2] - u[0]);
        let den = d1.x * d2.y - d2.x * d1.y;
        let f = if den == 0.0 { 1.0 } else { 1.0 / den };
        let t = (f * (d2.y * e1 - d1.y * e2)).try_normalize().unwrap_or(Vec3::X);
        let b = f * (d1.x * e2 - d2.x * e1);
        // 四边形拆出来的两个三角形，外框的中心都是四边形的中心
        let mid = (u[0].min(u[1]).min(u[2]) + u[0].max(u[1]).max(u[2])) * 0.5;
        let words = out.entry(key).or_default();
        for (v, uv) in tri.iter().zip(uv) {
            // 手的位置在相机空间里，法线给的却是世界方向，转过去
            let n = if key.2 { view.transform_vector3(Vec3::from(v.normal)) } else { Vec3::from(v.normal) };
            let side = if b.dot(t.cross(n)) < 0.0 { -1.0 } else { 1.0 };
            let light = |x: f32| (x.clamp(0.0, 1.0) * 240.0).round() as u32;
            words.extend(v.pos.map(f32::to_bits));
            words.push(u32::from_le_bytes(v.color.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)));
            words.extend(uv.map(f32::to_bits));
            words.push(10 << 16);
            words.push(light(v.light[1]) | light(v.light[0]) << 16);
            words.extend([snorm([n.x, n.y, n.z, 0.0]), snorm([t.x, t.y, t.z, side]), mid.x.to_bits(), mid.y.to_bits()]);
        }
    }
}

/// 选中框的棱展成朝着相机的四边形（Iris 的 iris_widen_lines、26.3 的 rendertype_lines）。线宽照 26.3 `Window.getAppropriateLineWidth`。
fn lines(edges: &[[[f32; 3]; 2]], fov_y: f32, screen: [f32; 2]) -> Vec<EntityVertex> {
    // 离相机 1 格远的半个线宽
    let half = (screen[0] / 1920.0 * 2.5).max(2.5) * (fov_y * 0.5).tan() / screen[1];
    let mut out = Vec::with_capacity(edges.len() * 6);
    for edge in edges {
        let [a, b] = edge.map(Vec3::from);
        let Some(along) = (b - a).try_normalize() else { continue };
        let side = |p: Vec3| p.cross(along).normalize_or_zero() * p.length() * half;
        let corners = [a - side(a), b - side(b), b + side(b), a + side(a)];
        for i in [0, 1, 2, 0, 2, 3] {
            // 原版 BLOCK_OUTLINE 的颜色：黑，不透明度 0x66
            out.push(EntityVertex { pos: corners[i].into(), normal: along.into(), color: [0.0, 0.0, 0.0, 0.4], light: [1.0; 2], info: [4, 0, 0, 0], ..Default::default() });
        }
    }
    out
}

/// 正在挖的方块外面套一个盒子，贴裂纹。盒子照选中框的大小；没有选中框的按整格。
fn crack(block: Vec3, layer: u32, edges: &[[[f32; 3]; 2]]) -> Vec<EntityVertex> {
    let ends = || edges.iter().flatten().map(|p| Vec3::from(*p) - block).filter(|p| p.cmpge(Vec3::splat(-0.01)).all() && p.cmple(Vec3::splat(1.01)).all());
    let (lo, hi) = if ends().next().is_some() { (ends().fold(Vec3::MAX, Vec3::min), ends().fold(Vec3::MIN, Vec3::max)) } else { (Vec3::ZERO, Vec3::ONE) };
    // 比方块大一点点，免得和它的面抢深度
    let (lo, hi) = (lo.max(Vec3::ZERO) - 0.002, hi.min(Vec3::ONE) + 0.002);
    let mut out = Vec::with_capacity(36);
    for axis in 0..3 {
        // 看着这一面时的左右、上下
        let (u, v) = [(2, 1), (0, 2), (0, 1)][axis];
        for (at, sign) in [(lo, -1.0), (hi, 1.0)] {
            for i in [0, 1, 2, 0, 2, 3] {
                let (s, t) = [(0, 0), (1, 0), (1, 1), (0, 1)][i];
                let mut p = at;
                p[u] = [lo, hi][s][u];
                p[v] = [lo, hi][t][v];
                let mut normal = [0.0; 3];
                normal[axis] = sign;
                let uv = [p[u].clamp(0.0, 1.0), 1.0 - p[v].clamp(0.0, 1.0)];
                out.push(EntityVertex { pos: (block + p).into(), uv, normal, color: [1.0; 4], light: [1.0; 2], info: [1, layer, 0, 0] });
            }
        }
    }
    out
}

/// 要展开的一次：第几个四边形起、几个、第几个实例起、几个，写到哪。
#[derive(Clone, Copy)]
struct Expand {
    models: bool,
    first_quad: u32,
    quads: u32,
    first: u32,
    count: u32,
    to: u32,
}

pub struct Entities {
    vertices: Buffer,
    quads: Buffer,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    /// [生物, 模型][帧]
    sets: [[vk::DescriptorSet; FRAMES]; 2],
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

impl Entities {
    /// `parts`：生物、模型各自的顶点、实例、骨头缓冲，后两个给一帧占多少字节。
    pub fn new(gpu: &Gpu, parts: [(&Buffer, (&Buffer, u64), (&Buffer, u64)); 2]) -> R<Entities> {
        use vk::BufferUsageFlags as U;
        let ty = vk::DescriptorType::STORAGE_BUFFER;
        let dev = &gpu.device;
        let vertices = Buffer::new(gpu, (MAX_VERTICES * FRAMES) as u64 * STRIDE as u64, U::VERTEX_BUFFER, Location::Upload)?;
        let quads = Buffer::new(gpu, MAX_QUADS as u64 * 4 * STRIDE as u64, U::VERTEX_BUFFER | U::STORAGE_BUFFER, Location::Device)?;
        let bindings: Vec<_> = (0..4).map(|i| vk::DescriptorSetLayoutBinding::default().binding(i).descriptor_type(ty).descriptor_count(1).stage_flags(vk::ShaderStageFlags::COMPUTE)).collect();
        let n = 2 * FRAMES as u32;
        unsafe {
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let sizes = [vk::DescriptorPoolSize { ty, descriptor_count: 4 * n }];
            let pool = dev.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(n).pool_sizes(&sizes), None)?;
            let all = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&vec![set_layout; n as usize]))?;
            let sets: [[vk::DescriptorSet; FRAMES]; 2] = std::array::from_fn(|k| std::array::from_fn(|f| all[k * FRAMES + f]));
            for (k, (v, (mobs, mob_bytes), (bones, bone_bytes))) in parts.into_iter().enumerate() {
                for (f, set) in sets[k].iter().enumerate() {
                    let f = f as u64;
                    let list = [(v, 0, vk::WHOLE_SIZE), (mobs, f * mob_bytes, mob_bytes), (bones, f * bone_bytes, bone_bytes), (&quads, 0, vk::WHOLE_SIZE)];
                    for (i, (b, offset, range)) in list.into_iter().enumerate() {
                        let info = [vk::DescriptorBufferInfo { buffer: b.handle, offset, range }];
                        dev.update_descriptor_sets(&[vk::WriteDescriptorSet::default().dst_set(*set).dst_binding(i as u32).descriptor_type(ty).buffer_info(&info)], &[]);
                    }
                }
            }
            let push = [vk::PushConstantRange { stage_flags: vk::ShaderStageFlags::COMPUTE, offset: 0, size: 32 }];
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]).push_constant_ranges(&push), None)?;
            let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/pack_skin.spv"))[..])).expect("SPIR-V");
            let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let stage = vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::COMPUTE).module(module).name(c"cs_main");
            let made = dev.create_compute_pipelines(vk::PipelineCache::null(), &[vk::ComputePipelineCreateInfo::default().stage(stage).layout(layout)], None).map_err(|(_, e)| e);
            dev.destroy_shader_module(module, None);
            Ok(Entities { vertices, quads, set_layout, pool, sets, layout, pipeline: made?[0] })
        }
    }

    /// 写这一帧的顶点、录展开，返回要画的批次。`scale`：生物皮肤坐标乘多少。
    pub fn prepare(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, input: &crate::terrain::FrameInput, atlas: &Atlas, scale: [f32; 2], screen: [f32; 2]) -> Vec<Batch> {
        let mut out = Vec::new();
        let mut sorted = BTreeMap::new();
        let view = input.camera.view;
        convert(&input.entities, false, &atlas.header, view, &mut sorted);
        convert(&input.glass_entities, true, &atlas.header, view, &mut sorted);
        let mut extra = |list: Vec<EntityVertex>, g| {
            let mut one = BTreeMap::new();
            convert(&list, false, &atlas.header, view, &mut one);
            sorted.extend(one.into_values().map(|words| ((g, Skin::Atlas, false), words)));
        };
        if !input.outline.is_empty() {
            extra(lines(&input.outline, input.camera.fov_y, screen), Geometry::Line);
        }
        if !input.cracks.is_empty() {
            let cam = &input.camera;
            let at = |block| (glam::IVec3::from(block) - cam.block).as_vec3() - cam.frac;
            let list = input.cracks.iter().take(crate::terrain::MAX_CRACKS).flat_map(|&(block, layer)| crack(at(block), layer, &input.outline));
            extra(list.collect(), Geometry::DamagedBlock);
        }
        let mut casters = BTreeMap::new();
        // 粒子、雨雪不投影子；别处另给的（自己的身体）只进阴影
        let solid = input.entities.iter().any(|v| v.info[3] == 0);
        if solid {
            let own: Vec<_> = input.entities.chunks_exact(3).filter(|t| t[0].info[3] == 0 && !matches!(t[0].info[2] & 255, 2 | 5 | 6)).flatten().copied().collect();
            convert(&own, false, &atlas.header, view, &mut casters);
        }
        convert(&input.shadow_entities, false, &atlas.header, view, &mut casters);

        let person = |s: Skin| if s == Skin::Player { "player" } else { "" };
        let base = frame * MAX_VERTICES;
        let mut at = 0;
        let mut put = |words: &[u32]| -> Option<Source> {
            let n = words.len() / 12;
            if at + n > MAX_VERTICES {
                return None;
            }
            let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            self.vertices.write((base + at) as u64 * STRIDE as u64, &bytes);
            at += n;
            Some(Source::Vertices((base + at - n) as u32, n as u32))
        };
        for (&(geometry, skin, hand), words) in &sorted {
            out.extend(put(words).map(|source| Batch { geometry, skin, name: person(skin), hand, source }));
        }
        for (&(g, skin, _), words) in &casters {
            let geometry = if g == Geometry::Block { Geometry::ShadowBlock } else { Geometry::ShadowEntities };
            out.extend(put(words).map(|source| Batch { geometry, skin, name: person(skin), hand: false, source }));
        }

        let mut jobs: Vec<Expand> = Vec::new();
        let mut used = 0;
        let mut expand = |geometry, skin, name, hand, models, [first_quad, quads, first, count]: [u32; 4]| {
            let n = quads * count;
            if n == 0 || used + n > MAX_QUADS {
                return;
            }
            jobs.push(Expand { models, first_quad, quads, first, count, to: used });
            out.push(Batch { geometry, skin, name, hand, source: Source::Quads(used, n) });
            used += n;
        };
        for (list, g) in [(&input.mobs.draws, Geometry::Entities), (&input.mobs.casters, Geometry::ShadowEntities)] {
            for d in list {
                expand(g, Skin::Mobs, d.name, false, false, [d.first_quad, d.quads, d.first, d.count]);
            }
        }
        for (list, g, hand) in [(&input.models.world, Geometry::Entities, false), (&input.models.hands, Geometry::Hand, true), (&input.models.casters, Geometry::ShadowEntities, false)] {
            for d in list {
                expand(g, Skin::Model(d.texture), "", hand, true, [d.first_quad, d.quads, d.instance, 1]);
            }
        }
        if jobs.is_empty() {
            return out;
        }
        unsafe {
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            let mut bound = None;
            for j in &jobs {
                if bound != Some(j.models) {
                    bound = Some(j.models);
                    dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[self.sets[j.models as usize][frame]], &[]);
                }
                let total = j.quads * j.count;
                let s = if j.models { [1.0; 2] } else { scale };
                let push = [j.first_quad, j.quads, j.first, j.to, total, 0, s[0].to_bits(), s[1].to_bits()];
                let bytes: Vec<u8> = push.iter().flat_map(|w| w.to_le_bytes()).collect();
                dev.cmd_push_constants(cmd, self.layout, vk::ShaderStageFlags::COMPUTE, 0, &bytes);
                dev.cmd_dispatch(cmd, total.div_ceil(64), 1, 1);
            }
        }
        barrier(dev, cmd);
        out
    }

    /// 管线和描述符已经绑好；`constant` 是常数属性的缓冲。
    pub fn draw(&self, dev: &ash::Device, cmd: vk::CommandBuffer, index: vk::Buffer, constant: (vk::Buffer, u64), source: Source) {
        unsafe {
            match source {
                Source::Vertices(first, n) => {
                    dev.cmd_bind_vertex_buffers(cmd, 0, &[self.vertices.handle, constant.0], &[0, constant.1]);
                    dev.cmd_draw(cmd, n, 1, first, 0);
                }
                Source::Quads(first, n) => {
                    dev.cmd_bind_vertex_buffers(cmd, 0, &[self.quads.handle, constant.0], &[0, constant.1]);
                    dev.cmd_bind_index_buffer(cmd, index, 0, vk::IndexType::UINT32);
                    dev.cmd_draw_indexed(cmd, n * 6, 1, 0, first as i32 * 4, 0);
                }
            }
        }
    }

    pub fn destroy(&self, gpu: &Gpu) {
        self.vertices.destroy(gpu);
        self.quads.destroy(gpu);
        unsafe {
            gpu.device.destroy_pipeline(self.pipeline, None);
            gpu.device.destroy_pipeline_layout(self.layout, None);
            gpu.device.destroy_descriptor_pool(self.pool, None);
            gpu.device.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

/// 覆盖层贴图 16×16 RGBA8：上半边是受伤的红，下半边从左到右越来越白（OverlayTexture.java）。
/// 着色器读出来以后 `entityColor = (rgb, 1 - a)`。
pub fn overlay() -> Vec<u8> {
    let mut out = Vec::with_capacity(1024);
    for y in 0..16 {
        for x in 0..16 {
            let a = ((1.0 - x as f32 / 15.0 * 0.75) * 255.0) as u8;
            out.extend(if y < 8 { [255, 0, 0, 0xb2] } else { [255, 255, 255, a] });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> [u32; 16] {
        let mut h = [0; 16];
        // 256 格一行，4096×1024 像素，大图从第 20 行起，白格是第 5000 层
        (h[0], h[1], h[2], h[3], h[6]) = (256, 4096, 1024, 20, 5000);
        h
    }

    #[test]
    fn layers_land_in_their_cells() {
        let h = header();
        // 第 257 层在第 1 行第 1 格
        assert_eq!(atlas_uv(&h, 1, 257, [1.0, 0.5]), [32.0 / 4096.0, 24.0 / 1024.0]);
        // 第 65 张大图在第 24 行第 4 格起
        assert_eq!(atlas_uv(&h, 2, 65, [0.5, 0.0]), [(64.0 + 32.0) / 4096.0, 384.0 / 1024.0]);
        assert_eq!(atlas_uv(&h, 4, 0, [9.0, 9.0]), [(5000 % 256 * 16 + 8) as f32 / 4096.0, (5000 / 256 * 16 + 8) as f32 / 1024.0]);
    }

    #[test]
    fn entity_ids_follow_the_model_name() {
        let ids = BTreeMap::from([("minecraft:sheep".to_string(), 7), ("minecraft:ender_pearl".into(), 9)]);
        assert_eq!(["sheep", "sheep_wool", "ender_pearl", "cow", ""].map(|n| id(&ids, n)), [7, 7, 9, -1, -1]);
    }

    #[test]
    fn outlines_are_as_wide_as_vanilla() {
        // 正前方 10 格处一条横线，1920×1080、竖直视野 90 度：宽 2.5 像素
        let v = lines(&[[[-1.0, 0.0, -10.0], [1.0, 0.0, -10.0]]], std::f32::consts::FRAC_PI_2, [1920.0, 1080.0]);
        assert_eq!(v.len(), 6);
        let y = |i: usize| v[i].pos[1] / -v[i].pos[2] * 540.0;
        let (lo, hi) = (0..6).map(y).fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)));
        assert!((hi - lo - 2.5).abs() < 0.03, "{lo} {hi}");
    }

    #[test]
    fn cracks_fit_the_outline() {
        let at = Vec3::new(2.0, -1.0, 3.0);
        let span = |v: &[EntityVertex], k: usize| v.iter().map(|v| v.pos[k] - at[k]).fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)));
        let close = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.004 && (a.1 - b.1).abs() < 0.004;
        let full = crack(at, 7, &[]);
        assert_eq!(full.len(), 36);
        assert!((0..3).all(|k| close(span(&full, k), (0.0, 1.0))));
        // 半砖：高只有一半，贴图也只取下半张
        let slab = crack(at, 7, &[[[2.0, -1.0, 3.0], [3.0, -0.5, 4.0]]]);
        assert!(close(span(&slab, 1), (0.0, 0.5)));
        let side = slab.iter().filter(|v| v.normal[1] == 0.0).map(|v| v.uv[1]).fold(f32::MAX, f32::min);
        assert!((side - 0.5).abs() < 0.004, "{side}");
    }

    #[test]
    fn vertices_are_sorted_by_program_and_texture() {
        let v = |tex, kind, hand| [EntityVertex { info: [tex, 0, kind, hand], ..Default::default() }; 3];
        let list = [v(0, 1, 0), v(1, 2, 0), v(1, 3, 0), v(0, 1, 1), v(1, 1, 2), v(0, 1, 0)].concat();
        let mut out = BTreeMap::new();
        convert(&list, false, &header(), Mat4::IDENTITY, &mut out);
        let got: Vec<_> = out.iter().map(|(k, w)| (*k, w.len() / 12)).collect();
        assert_eq!(got, [
            ((Geometry::Block, Skin::Atlas, false), 3),
            ((Geometry::Entities, Skin::Player, false), 6),
            ((Geometry::Hand, Skin::Player, true), 3),
            ((Geometry::Particles, Skin::Atlas, false), 3),
        ]);
    }
}
