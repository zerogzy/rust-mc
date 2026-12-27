//! 方块和物品外观烘焙：读原版 jar 里的 blockstates / models / items / textures，算成引擎直接能用的四边形和材质。

use crate::mip::{self, Strategy};
use crate::model::{self, ModelQuad, Models, RawModel, Tex, nearest_dir, strip, vec3};
use crate::states::{self, BlockStates, Variant};
use crate::{Error, Jar, Rgba};
use glam::Vec3;
use rayon::prelude::*;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use world::blocks::{Registry, flag, reg};
use world::branch::{self, Bark};
use world::visual::{self, BIG, Choice, DETAIL, Entry, ItemLook, Look, Material, NONE, Quad, Visuals, mflag, qflag};

/// 缺失贴图的名字，也能写在 [`bake`] 的 `extra` 里要它的贴图层。
pub use crate::model::MISSING;

/// 会动的贴图：第 `layer` 层按时间换内容。
pub struct Animation {
    pub layer: u32,
    /// 每一帧的 5 级 mip。
    frames: Vec<Vec<u8>>,
    /// (帧号, 持续几刻)。
    order: Vec<(u32, u32)>,
    interpolate: bool,
    /// 各帧时长的和（大于 0）；用 u64，帧时长最大是 i32::MAX，加起来 u32 放不下。
    total: u64,
}

impl Animation {
    /// 某一刻该显示的内容；和上一刻一样时返回 None。
    pub fn at(&self, tick: u64) -> Option<Vec<u8>> {
        let mut t = tick % self.total;
        let mut i = 0;
        while t >= self.order[i].1 as u64 {
            t -= self.order[i].1 as u64;
            i += 1;
        }
        let (f, len) = self.order[i];
        let a = &self.frames[f as usize];
        if !self.interpolate || t == 0 {
            return (t == 0).then(|| a.clone());
        }
        let b = &self.frames[self.order[(i + 1) % self.order.len()].0 as usize];
        let k = t as f32 / len as f32;
        Some(a.iter().zip(b).enumerate().map(|(i, (&x, &y))| if i & 3 == 3 { x } else { (x as f32 * (1.0 - k) + y as f32 * k) as u8 }).collect())
    }
}

pub struct Baked {
    pub visuals: Visuals,
    /// 16×16 的贴图，每层 5 级 mip 连着放。
    pub layers: Vec<Vec<u8>>,
    /// 64×64 的大图（不够大的放左上角）。
    pub big: Vec<Vec<u8>>,
    pub animations: Vec<Animation>,
    /// 指定要的额外贴图在哪一层。
    pub extra: HashMap<String, (u32, [f32; 2])>,
}

// ---------------- 颜色 ----------------

const WHITE: u32 = 0xffffff;
/// 颜色的最高字节记着它跟着气候变的是哪一种（qflag::CLIMATE）。
const GRASS_TINT: u32 = 1 << 24;
const FOLIAGE_TINT: u32 = 2 << 24;
/// 静水在贴图数组里的第几层（terrain.wgsl 的 WATER_STILL）。
const WATER_LAYER: u32 = 10;

fn pack_rgb(c: [u8; 3]) -> u32 {
    c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16
}

fn from_argb(v: i64) -> u32 {
    let v = v as i32 as u32;
    pack_rgb([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// 模型里写死的颜色（model::FIXED_TINT）。
fn fixed_tint(index: i32) -> u32 {
    pack_rgb([(index >> 16) as u8, (index >> 8) as u8, index as u8])
}

fn linear(c: u32) -> [f32; 3] {
    [c & 255, c >> 8 & 255, c >> 16 & 255].map(|c| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    })
}

struct Colors {
    grass: u32,
    foliage: u32,
    dry: u32,
}

impl Colors {
    /// 原版 BlockColors（平原群系）。
    fn tint(&self, r: &Registry, id: world::BlockId, index: i32) -> u32 {
        if index < 0 {
            return WHITE;
        }
        if index & model::FIXED_TINT != 0 {
            return fixed_tint(index);
        }
        if r.state(id).flag(world::blocks::flag::GRASS_TINT) {
            return self.grass | GRASS_TINT;
        }
        let num = |p: &str| r.get(id, p).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        match r.block(id).name {
            "large_fern" | "tall_grass" | "fern" | "short_grass" | "potted_fern" | "bush" | "grass_block" | "sugar_cane" => self.grass | GRASS_TINT,
            "pink_petals" | "wildflowers" if index > 0 => self.grass | GRASS_TINT,
            "spruce_leaves" => from_argb(-10380959),
            "birch_leaves" => from_argb(-8345771),
            "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" | "mangrove_leaves" | "vine" => self.foliage | FOLIAGE_TINT,
            "leaf_litter" => self.dry,
            // 树篱跟着同一种树叶
            n if n.ends_with("_hedge") => match n {
                "spruce_hedge" => from_argb(-10380959),
                "birch_hedge" => from_argb(-8345771),
                "cherry_hedge" | "azalea_hedge" | "pale_oak_hedge" => WHITE,
                "mangrove_hedge" => from_argb(-7158200),
                _ => self.foliage | FOLIAGE_TINT,
            },
            "light_stove" | "dark_stove" if r.is(id, "lit", "true") => pack_rgb([255, 203, 203]),
            "redstone_wire" => {
                let p = num("power") as f32 / 15.0;
                let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
                pack_rgb([c(p * 0.6 + if p > 0.0 { 0.4 } else { 0.3 }), c(p * p * 0.7 - 0.5), c(p * p * 0.6 - 0.7)])
            }
            "attached_melon_stem" | "attached_pumpkin_stem" => from_argb(-2046180),
            "melon_stem" | "pumpkin_stem" => {
                let a = num("age");
                pack_rgb([(a * 32).min(255) as u8, (255 - a * 8) as u8, (a * 4) as u8])
            }
            "lily_pad" => from_argb(-14647248),
            // CatwalkBlock.getRenderColour：钢 / 铝栈道栏杆 tintindex 1 = 染料的 getTextColor
            "steel_catwalk" | "steel_catwalk_stairs" | "alu_catwalk" | "alu_catwalk_stairs" if index == 1 => {
                let i = r.get(id, "dye").and_then(|d| DYES.iter().position(|&x| x == d)).unwrap_or(0);
                let c: u32 = [0xFFFFFF, 0xFF681F, 0xFF00FF, 0x9AC0CD, 0xFFFF00, 0xBFFF00, 0xFF60A7, 0x808080, 0xD3D3D3, 0x00FFFF, 0xA020F0, 0x0000FF, 0x8B4513, 0x00FF00, 0xFF0000, 0x000000][i];
                pack_rgb([(c >> 16) as u8, (c >> 8) as u8, c as u8])
            }
            _ => WHITE,
        }
    }
}

const DYES: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

// ---------------- 输出表（去重） ----------------

#[derive(Default)]
struct Out {
    quads: Vec<Quad>,
    /// 四边形的 32 位哈希 → 第一个这样哈希的四边形（见 [`Out::quad`]）
    quad_ids: world::fast::Map<u32, u32>,
    /// 和 `quad_ids` 里的哈希撞了、内容不同的四边形
    quad_clash: world::fast::Map<[u8; 96], u32>,
    materials: Vec<Material>,
    models: Vec<Vec<Entry>>,
    model_ids: world::fast::Map<Vec<Entry>, u32>,
}

impl Out {
    fn quad(&mut self, q: Quad) -> u32 {
        // 表里存完整的 96 字节键时，几十万项的表有几十 MB，每次查都不在缓存里（实测每次约 240 ns）。
        // 所以主表只存 32 位哈希 → 第一个这样哈希的四边形，命中后再按字节核对；
        // 哈希一样、内容不同的放进按完整字节查的备用表（几十万个里只有几个）。
        use std::hash::BuildHasher;
        let key = quad_bytes(&q);
        let h = self.quad_ids.hasher().hash_one(key) as u32;
        let next = self.quads.len() as u32;
        match self.quad_ids.entry(h) {
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(next);
            }
            std::collections::hash_map::Entry::Occupied(e) => {
                let i = *e.get();
                if quad_bytes(&self.quads[i as usize]) == key {
                    return i;
                }
                match self.quad_clash.entry(key) {
                    std::collections::hash_map::Entry::Occupied(c) => return *c.get(),
                    std::collections::hash_map::Entry::Vacant(c) => {
                        c.insert(next);
                    }
                }
            }
        }
        self.quads.push(q);
        next
    }

    fn material(&mut self, m: Material) -> u16 {
        self.materials.iter().position(|x| *x == m).unwrap_or_else(|| {
            self.materials.push(m);
            self.materials.len() - 1
        }) as u16
    }

    fn model(&mut self, e: Vec<Entry>) -> u32 {
        if let Some(&i) = self.model_ids.get(&e) {
            return i;
        }
        let i = self.models.len() as u32;
        self.models.push(e.clone());
        self.model_ids.insert(e, i);
        i
    }
}

/// 一种方块样子：已经算好、还没登记进 [`Out`]。
enum Draft {
    /// 整格方块的候选（权重, 六面材质），随机转向已经合并过。
    Cube(Vec<(u32, [Material; 6])>),
    /// 选中的各部分里每个变体的（权重, 四边形和剔除方向）；特殊模型（箱子、旗帜……）的四边形接在最后。
    Parts { multi: bool, parts: Vec<Vec<(u32, VariantQuads)>>, special: Option<Vec<Quad>> },
}

/// 一个变体的四边形（带剔除方向）和所在方块要不要随机偏移：登记出来的模型只由这两样决定，
/// 登记时按它整体查缓存，省掉逐个四边形查表。哈希在并行的那一步先算好。
struct VariantQuads {
    hash: u64,
    offset: bool,
    qs: Vec<(Quad, u8)>,
}

impl VariantQuads {
    fn new(qs: Vec<(Quad, u8)>, offset: bool) -> Self {
        use std::hash::Hasher;
        let mut h = world::fast::Mix::default();
        h.write_u8(offset as u8);
        for (q, cull) in &qs {
            h.write(&quad_bytes(q));
            h.write_u8(*cull);
        }
        VariantQuads { hash: h.finish(), offset, qs }
    }
}

impl PartialEq for VariantQuads {
    fn eq(&self, o: &Self) -> bool {
        // 和 `Out::quad` 一样按字节比
        self.offset == o.offset && self.qs.len() == o.qs.len() && self.qs.iter().zip(&o.qs).all(|(a, b)| a.1 == b.1 && quad_bytes(&a.0) == quad_bytes(&b.0))
    }
}
impl Eq for VariantQuads {}
impl std::hash::Hash for VariantQuads {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        h.write_u64(self.hash);
    }
}

/// 直接用 [`VariantQuads`] 先算好的哈希。
#[derive(Default)]
struct Passed(u64);

impl std::hash::Hasher for Passed {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("只给 VariantQuads 用")
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = v;
    }
}

fn quad_bytes(q: &Quad) -> [u8; 96] {
    // Quad 是 repr(C)、没有空隙的 96 字节。
    unsafe { std::mem::transmute(*q) }
}

/// 一个方块全部状态的样子（`bake` 里并行算的那一步的结果）。
struct BlockDraft {
    /// 每个状态用 `drafts` 里的第几种。
    which: Vec<u32>,
    /// 每个状态的粒子贴图层和染色；None = 没有，保持默认。
    particle: Vec<Option<(u32, u32)>>,
    /// 按第一次出现的顺序。
    drafts: Vec<Draft>,
}

// ---------------- 整格方块 ----------------

/// 着色器里每个朝向的标准贴图坐标（terrain.wgsl 里那张表），输入是格内 0/1 角。
fn canonical(d: usize, p: [f32; 3]) -> [f32; 2] {
    let [x, y, z] = p;
    match d {
        0 => [1.0 - z, 1.0 - y],
        1 => [z, 1.0 - y],
        2 => [x, z],
        3 => [x, 1.0 - z],
        4 => [x, 1.0 - y],
        _ => [1.0 - x, 1.0 - y],
    }
}

/// 这个面能不能用“标准坐标转 r×90° 再镜像”表示；能就返回 (r, 镜像)。
fn uv_turn(q: &ModelQuad) -> Option<(u32, bool)> {
    for r in 0..4u32 {
        for mirror in [false, true] {
            let ok = (0..4).all(|i| {
                let [x, y] = canonical(q.dir, q.pos[i]);
                let [mut u, v] = match r {
                    1 => [1.0 - y, x],
                    2 => [1.0 - x, 1.0 - y],
                    3 => [y, 1.0 - x],
                    _ => [x, y],
                };
                if mirror {
                    u = 1.0 - u;
                }
                (u - q.uv[i][0]).abs() < 1e-3 && (v - q.uv[i][1]).abs() < 1e-3
            });
            if ok {
                return Some((r, mirror));
            }
        }
    }
    None
}

const TURN: u32 = 3 << mflag::ROT | mflag::MIRROR;

/// 模型是不是整格方块：每面一张整图（可以再叠一张镂空的）。是就给出六面材质。
fn as_cube(quads: &[ModelQuad], flat: bool, tint: &dyn Fn(i32) -> u32) -> Option<[Material; 6]> {
    if quads.len() < 6 || quads.len() > 12 {
        return None;
    }
    let mut out: [Option<Material>; 6] = [None; 6];
    for q in quads {
        if q.cull as usize != q.dir || q.shade != 7 || q.layer & BIG != 0 {
            return None;
        }
        let plane = if q.dir % 2 == 0 { 1.0 } else { 0.0 };
        if q.pos.iter().any(|p| p[q.dir / 2] != plane || p.iter().any(|v| *v != 0.0 && *v != 1.0)) {
            return None;
        }
        let (r, m) = uv_turn(q)?;
        let turn = r << mflag::ROT | if m { mflag::MIRROR } else { 0 };
        let t = tint(q.tint);
        match &mut out[q.dir] {
            slot @ None => {
                let mut f = turn | q.emit << mflag::EMIT;
                let mut set = |on: bool, bit: u32| f |= if on { bit } else { 0 };
                set(flat, mflag::FLAT);
                set(q.cutout, mflag::CUTOUT);
                set(q.translucent, mflag::TRANSLUCENT);
                set(t != WHITE, mflag::TINT_BASE);
                f |= (t >> 24) << mflag::CLIMATE;
                *slot = Some(Material { base: q.layer, overlay: u32::MAX, flags: f, tint: linear(t) });
            }
            Some(b) => {
                if b.overlay != u32::MAX || q.translucent || b.flags & TURN != turn || b.flags & (mflag::CUTOUT | mflag::TRANSLUCENT) != 0 {
                    return None;
                }
                b.overlay = q.layer;
                if t != WHITE {
                    if b.flags & mflag::TINT_BASE != 0 && b.tint != linear(t) {
                        return None;
                    }
                    b.flags |= mflag::TINT_OVER | (t >> 24) << mflag::CLIMATE;
                    b.tint = linear(t);
                }
            }
        }
    }
    let v: Option<Vec<Material>> = out.into_iter().collect();
    v.map(|v| v.try_into().ok().unwrap())
}

/// 随机变体能不能交给着色器按位置转（能的话相邻方块还能合并成大面）。
fn fold_random(list: &[(u32, [Material; 6])]) -> Option<[Material; 6]> {
    if list.len() != 4 || list.iter().any(|v| v.0 != list[0].0) {
        return None;
    }
    let a = list[0].1;
    if a.iter().any(|m| m.flags & TURN != 0) {
        return None;
    }
    let side = [0, 1, 4, 5];
    let plain = |m: Material| Material { flags: m.flags & !TURN, ..m };
    // 绕 Y 转 4 个方向：侧面都一样，只有顶底面在转。
    let spins: HashSet<u32> = list.iter().map(|(_, v)| v[2].flags & TURN).collect();
    if list.iter().all(|(_, v)| side.iter().all(|&d| v[d] == a[0]) && plain(v[2]) == a[2] && plain(v[3]) == a[3]) && spins.len() == 4 && spins.iter().all(|s| s & mflag::MIRROR == 0) {
        let mut m = a;
        m[2].flags |= mflag::RAND_ROT;
        m[3].flags |= mflag::RAND_ROT;
        return Some(m);
    }
    // 镜像 × 转 180°（石头、基岩）：六面同一张图。
    let half = 2 << mflag::ROT;
    if list.iter().all(|(_, v)| v.iter().all(|m| plain(*m) == a[0])) {
        let kinds: HashSet<(u32, u32)> = list.iter().map(|(_, v)| (v[4].flags & TURN, v[2].flags & TURN)).collect();
        let want = HashSet::from([(0, 0), (mflag::MIRROR, mflag::MIRROR), (0, half), (mflag::MIRROR, mflag::MIRROR | half)]);
        if kinds == want {
            return Some(a.map(|m| Material { flags: m.flags | mflag::RAND_MIRROR, ..m }));
        }
    }
    None
}

// ---------------- 其他形状 ----------------

fn final_quad(q: &ModelQuad, tint: u32, flat: bool) -> Quad {
    let mut f = q.dir as u32 | q.shade << qflag::SHADE | q.emit << qflag::EMIT | (tint >> 24) << qflag::CLIMATE;
    let mut set = |on: bool, bit: u32| f |= if on { bit } else { 0 };
    set(flat, qflag::FLAT);
    set(q.cutout, qflag::CUTOUT);
    set(q.translucent, qflag::TRANSLUCENT);
    set(q.inside_out, qflag::INSIDE_OUT);
    Quad { pos: q.pos, uv: q.uv, layer: q.layer, flags: f, tint: tint & WHITE, pad: 0 }
}

/// 面是正对某个朝向的，返回它所在的平面（朝向轴上的坐标）。
fn plane(q: &Quad) -> Option<f32> {
    let a = q.dir() / 2;
    let v = q.pos[0][a];
    q.pos.iter().all(|p| (p[a] - v).abs() < 1e-5).then_some(v)
}

fn entry(out: &mut Out, q: Quad, cull: u8, offset: bool) -> Entry {
    let inside = q.pos.iter().all(|p| p.iter().all(|c| (-1e-4..=1.0001).contains(c)));
    let cutout = q.flags & qflag::CUTOUT != 0;
    let bucket = if q.flags >> qflag::SWAY & 3 != 0 {
        DETAIL
    } else if plane(&q).is_some() && inside && !offset && !cutout { q.dir() as u8 } else { NONE };
    Entry { quad: out.quad(q), bucket, cull, translucent: q.flags & qflag::TRANSLUCENT != 0 }
}

/// 半砖、楼梯、玻璃在远景里当不透明的整格画，六面各用什么材质（openspec 变更 far-roofs，design.md D2）。
/// 整格的模型用原来的六面；拼起来的每个朝向取第一个朝那边的四边形，没有就用顶面的，顶面也没有用碎屑的贴图。
fn roofs(out: &mut Out, looks: &[Look], of_state: &[u32], particle: &[(u32, u32)]) -> world::fast::Map<u32, [u16; 6]> {
    const HOLES: u32 = mflag::CUTOUT | mflag::TRANSLUCENT;
    let mut all = world::fast::Map::default();
    for id in (0..of_state.len() as u32).filter(|&id| world::is_roof(id)) {
        let sides: [Material; 6] = match &looks[of_state[id as usize] as usize] {
            Look::Cube(c) => c.list[0].1.map(|m| out.materials[m as usize]),
            look => {
                let parts: &[Choice<u32>] = if let Look::Parts { parts, .. } = look { parts } else { &[] };
                let quads: Vec<&Quad> = parts.iter().flat_map(|p| &out.models[p.list[0].1 as usize]).map(|e| &out.quads[e.quad as usize]).filter(|q| q.layer & BIG == 0).collect();
                let plain = |layer: u32, tint: u32, flags: u32| Material { base: layer, overlay: u32::MAX, flags: flags | if tint == WHITE { 0 } else { mflag::TINT_BASE }, tint: linear(tint) };
                let side = |d: usize| {
                    let q = quads.iter().find(|q| q.dir() == d)?;
                    Some(plain(q.layer, q.tint, (q.flags >> qflag::EMIT & 15) << mflag::EMIT | (q.flags >> qflag::CLIMATE & 3) << mflag::CLIMATE))
                };
                let (layer, tint) = particle[id as usize];
                let top = side(2).unwrap_or_else(|| plain(if layer & BIG == 0 { layer } else { 0 }, tint, 0));
                std::array::from_fn(|d| side(d).unwrap_or(top))
            }
        };
        all.insert(id, sides.map(|m| out.material(Material { flags: m.flags & !HOLES, ..m })));
    }
    all
}

/// 箱子、旗帜、头颅这些：导出时就已经是四边形了，这里只接上贴图。
fn special_quads(r: &Registry, tex: &HashMap<String, Tex>, special: u16) -> Vec<Quad> {
    r.specials[special as usize]
        .iter()
        .filter_map(|s| {
            let t = tex.get(s.tex)?;
            let n = Vec3::from(s.normal);
            let mut f = nearest_dir(n).unwrap_or(2) as u32 | 7 << qflag::SHADE | qflag::FLAT | qflag::ENTITY;
            if t.alpha.contains(&0) {
                f |= qflag::CUTOUT;
            }
            let tint = if s.tint == -1 { WHITE } else { from_argb(s.tint as i64) };
            let mut q = Quad {
                pos: s.v.map(|v| [v[0], v[1], v[2]]),
                uv: s.v.map(|v| [v[3] * t.scale[0], v[4] * t.scale[1]]),
                layer: t.layer,
                flags: f,
                tint,
                pad: 0,
            };
            // 顶点绕向和法线相反的翻过来。
            if Vec3::from(q.normal()).dot(n) < 0.0 {
                q.pos.reverse();
                q.uv.reverse();
            }
            Some(q)
        })
        .collect()
}

/// 平面物品（原版 ItemModelGenerator）：前后两面 + 每条透明边缘的侧面，厚 1/16。
fn extrude(t: &Tex, tint: u32, out: &mut Vec<Quad>) {
    let (w, h) = (t.w as i32, t.h as i32);
    let solid = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && t.alpha[(y * w + x) as usize] != 0;
    let half = t.alpha[..(w * h) as usize].iter().any(|&a| a != 0 && a != 255);
    let base = qflag::FLAT | 7 << qflag::SHADE | if half { qflag::TRANSLUCENT } else { qflag::CUTOUT };
    let (z0, z1) = (7.5 / 16.0, 8.5 / 16.0);
    let s = t.scale;
    let mut push = |dir: usize, pos: [[f32; 3]; 4], uv: [[f32; 2]; 4]| {
        out.push(Quad { pos, uv: uv.map(|c| [c[0] * s[0], c[1] * s[1]]), layer: t.layer, flags: base | dir as u32, tint, pad: 0 });
    };
    push(4, [[0.0, 1.0, z1], [0.0, 0.0, z1], [1.0, 0.0, z1], [1.0, 1.0, z1]], [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
    push(5, [[1.0, 1.0, z0], [1.0, 0.0, z0], [0.0, 0.0, z0], [0.0, 1.0, z0]], [[1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]]);
    let (fw, fh) = (w as f32, h as f32);
    // 找出一排里连续的边缘像素。
    let runs = |n: i32, edge: &dyn Fn(i32) -> bool| {
        let mut v = Vec::new();
        let mut i = 0;
        while i < n {
            let a = i;
            while i < n && edge(i) {
                i += 1;
            }
            if i > a {
                v.push((a as f32 / n as f32, i as f32 / n as f32));
            }
            i += 1;
        }
        v
    };
    // 侧面的贴图坐标取那一排像素的中心。
    for y in 0..h {
        let v = (y as f32 + 0.5) / fh;
        let (top, bottom) = (1.0 - y as f32 / fh, 1.0 - (y + 1) as f32 / fh);
        for (a, b) in runs(w, &|x| solid(x, y) && !solid(x, y - 1)) {
            push(2, [[a, top, z0], [a, top, z1], [b, top, z1], [b, top, z0]], [[a, v], [a, v], [b, v], [b, v]]);
        }
        for (a, b) in runs(w, &|x| solid(x, y) && !solid(x, y + 1)) {
            push(3, [[a, bottom, z1], [a, bottom, z0], [b, bottom, z0], [b, bottom, z1]], [[a, v], [a, v], [b, v], [b, v]]);
        }
    }
    for x in 0..w {
        let u = (x as f32 + 0.5) / fw;
        let (left, right) = (x as f32 / fw, (x + 1) as f32 / fw);
        for (a, b) in runs(h, &|y| solid(x, y) && !solid(x - 1, y)) {
            let p = left;
            push(1, [[p, 1.0 - a, z0], [p, 1.0 - b, z0], [p, 1.0 - b, z1], [p, 1.0 - a, z1]], [[u, a], [u, b], [u, b], [u, a]]);
        }
        for (a, b) in runs(h, &|y| solid(x, y) && !solid(x + 1, y)) {
            let p = right;
            push(0, [[p, 1.0 - a, z1], [p, 1.0 - b, z1], [p, 1.0 - b, z0], [p, 1.0 - a, z0]], [[u, a], [u, b], [u, b], [u, a]]);
        }
    }
}

// ---------------- 物品定义 ----------------

/// 物品定义里的一块：模型名或特殊模型的底子，平移，染色表。
pub(crate) struct ItemPart {
    pub(crate) model: Option<String>,
    base: Option<String>,
    shift: [f32; 3],
    tints: Vec<Value>,
}

/// 物品定义最外层按显示位置分（display_context）：界面里一种、手上一种（原版的望远镜）。
/// 返回 (界面 / 展示框用的, 手上用的 + 地上是否也用它)；手上和界面一样就没有第二份。
pub(crate) fn item_contexts(v: &Value) -> (Vec<ItemPart>, Option<(Vec<ItemPart>, bool)>) {
    let mut gui = Vec::new();
    if strip(v["type"].as_str().unwrap_or("")) == "select" && strip(v["property"].as_str().unwrap_or("")) == "display_context" {
        let cases = v["cases"].as_array().map_or(&[][..], |c| c.as_slice());
        let has = |c: &Value, k: &str| match &c["when"] {
            Value::Array(a) => a.iter().any(|w| w.as_str() == Some(k)),
            w => w.as_str() == Some(k),
        };
        let pick = |k: &str| cases.iter().find(|c| has(c, k)).map_or(&v["fallback"], |c| &c["model"]);
        let (g, h, ground) = (pick("gui"), pick("firstperson_righthand"), pick("ground"));
        if g.is_object() && h.is_object() && !std::ptr::eq(g, h) {
            item_parts(g, [0.0; 3], &mut gui);
            let mut held = Vec::new();
            item_parts(h, [0.0; 3], &mut held);
            return (gui, Some((held, std::ptr::eq(ground, h))));
        }
    }
    item_parts(v, [0.0; 3], &mut gui);
    (gui, None)
}

/// 只取静止放在背包里时的样子：select / condition / range_dispatch 走默认分支。
fn item_parts(v: &Value, shift: [f32; 3], out: &mut Vec<ItemPart>) {
    let t = strip(v["type"].as_str().unwrap_or(""));
    let shift = match vec3(&v["transformation"]["translation"]) {
        Some(m) => std::array::from_fn(|i| shift[i] + m[i]),
        None => shift,
    };
    let name = |k: &str| v[k].as_str().map(|s| strip(s).to_string());
    match t {
        "model" => out.push(ItemPart { model: name("model"), base: None, shift, tints: v["tints"].as_array().cloned().unwrap_or_default() }),
        "special" => out.push(ItemPart { model: None, base: name("base"), shift: [0.0; 3], tints: Vec::new() }),
        "composite" => v["models"].as_array().into_iter().flatten().for_each(|m| item_parts(m, shift, out)),
        "select" | "range_dispatch" => {
            let m = if v["fallback"].is_object() { &v["fallback"] } else { &v[if t == "select" { "cases" } else { "entries" }][0]["model"] };
            item_parts(m, shift, out);
        }
        "condition" => item_parts(&v["on_false"], shift, out),
        _ => {}
    }
}

// ---------------- 贴图 ----------------

pub(crate) struct Packed {
    pub(crate) name: String,
    pub(crate) tex: Tex,
    small: Vec<Vec<u8>>,
    big: Vec<u8>,
    order: Vec<(u32, u32)>,
    interpolate: bool,
}

/// 流动的水、岩浆是 32×32 的，切成 2×2 块 16×16（名字带 #0..#3）。
fn quarter(img: Rgba, k: u32) -> Rgba {
    let (ox, oy) = (k % 2 * 16, k / 2 * 16);
    let h = img.height / 2;
    let mut px = Vec::with_capacity((16 * h * 4) as usize);
    for y in 0..h {
        for x in 0..16 {
            px.extend(img.get(ox + x, y / 16 * 32 + oy + y % 16));
        }
    }
    Rgba { width: 16, height: h, pixels: px }
}

/// 模组流体的三张贴图和颜色（mod-fluids design.md D6），名字的写法和 [`bake`] 的 `extra` 一样（原版命名空间不写）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FluidSprites {
    pub still: String,
    pub flowing: String,
    pub overlay: Option<String>,
    /// 0xRRGGBB。
    pub tint: Option<u32>,
}

impl FluidSprites {
    /// 贴图数组里的名字：静止的、隔玻璃的 `#s`，流动的 `#f0`..`#f3`（[`fluid_part`]）。
    fn names(&self) -> impl Iterator<Item = String> + '_ {
        let one = |n: &str| format!("{}#s", model::strip(n));
        std::iter::once(one(&self.still)).chain(self.overlay.as_deref().map(one)).chain(self.flow_names())
    }

    fn flow_names(&self) -> impl Iterator<Item = String> + '_ {
        (0..4).map(|k| format!("{}#f{k}", model::strip(&self.flowing)))
    }
}

/// 模组流体贴图的一块：`s` 是整张，每帧就近缩放到 16×16；`f0`..`f3` 是每帧缩放到 32×32 再切的四块。
fn fluid_part(j: &mut Jar, file: &str, part: &str) -> Result<(Rgba, Value), String> {
    let img = j.texture(file).map_err(|_| "找不到".to_string())?;
    let meta = match j.read(&crate::asset_path("textures", file, ".png.mcmeta")) {
        Ok(b) => parse_json(&b),
        Err(_) => Value::Null,
    };
    let (img, mut meta) = match texture_fits(&img, &meta)? {
        Some(frame) => stack_frames(img, &meta, frame),
        None => (img, meta),
    };
    let h = meta["animation"]["height"].as_u64().map_or(img.height, |h| h as u32);
    if let Some(a) = meta.get_mut("animation").and_then(Value::as_object_mut) {
        a.remove("height"); // 缩放以后帧是正方形的
    }
    let quarter_of: Option<u32> = part.strip_prefix('f').and_then(|k| k.parse().ok());
    let size = if quarter_of.is_some() { 32 } else { 16 };
    let frames = img.height / h;
    let mut pixels = Vec::with_capacity((size * size * frames * 4) as usize);
    for y in 0..size * frames {
        for x in 0..size {
            pixels.extend(img.get(x * img.width / size, y / size * h + y % size * h / size));
        }
    }
    let img = Rgba { width: size, height: size * frames, pixels };
    Ok((if let Some(k) = quarter_of { quarter(img, k) } else { img }, meta))
}

/// Java `Number.intValue`（Mojang codec 读 json 数字用它）：整数取低 32 位，小数去掉小数部分。
pub(crate) fn java_int(v: &Value) -> Option<i32> {
    v.as_i64().map(|n| n as i32).or_else(|| v.as_u64().map(|n| n as i32)).or_else(|| v.as_f64().map(|f| f as i64 as i32))
}

/// 模组 jar 的贴图照 26.3 `SpriteResourceLoader` 检查：`animation` 段按 `AnimationMetadataSection.CODEC`（`width`、`height`、
/// `frametime` 是正整数，`interpolate` 是布尔，`frames` 的每一项是非负整数或 `{index 非负, time 正}`），图的宽高要是帧大小
/// （`calculateFrameSize`）的整数倍；`texture` 段按 `TextureMetadataSection.CODEC`（`blur`、`clamp` 是布尔，`mipmap_strategy` 是
/// 五种之一，`alpha_cutoff_bias` 是数）。段写了却是 `null` 也不行（`ResourceMetadata.getSection` 拿到 `JsonNull` 照样解析），段里
/// 的字段是 `null` 当没写（`JsonOps`）。不合格的当坏贴图（26.3 记错误、用缺失贴图）。有动画时返回帧的宽高。`meta` 是 `Null` 表示
/// 没有 .mcmeta 文件。
fn texture_fits(img: &Rgba, meta: &Value) -> Result<Option<(u32, u32)>, String> {
    if img.width == 0 || img.height == 0 {
        return Err("宽或高是 0".into());
    }
    if let Some(t) = meta.get("texture") {
        let t = t.as_object().ok_or_else(|| format!("texture 不是对象：{t}"))?;
        for k in ["blur", "clamp"] {
            if !matches!(t.get(k), None | Some(Value::Null | Value::Bool(_))) {
                return Err(format!("texture 的 {k} 不是布尔：{}", t[k]));
            }
        }
        if !matches!(t.get("mipmap_strategy"), None | Some(Value::Null)) && !matches!(t["mipmap_strategy"].as_str(), Some("auto" | "mean" | "cutout" | "strict_cutout" | "dark_cutout")) {
            return Err(format!("texture 的 mipmap_strategy 不认识：{}", t["mipmap_strategy"]));
        }
        if !matches!(t.get("alpha_cutoff_bias"), None | Some(Value::Null | Value::Number(_))) {
            return Err(format!("texture 的 alpha_cutoff_bias 不是数：{}", t["alpha_cutoff_bias"]));
        }
    }
    let Some(anim) = meta.get("animation") else { return Ok(None) };
    if !anim.is_object() {
        return Err(format!("animation 不是对象：{anim}"));
    }
    let positive = |k: &str, v: &Value| -> Result<Option<u32>, String> {
        match v {
            Value::Null => Ok(None),
            v => match java_int(v) {
                Some(n) if n > 0 => Ok(Some(n as u32)),
                _ => Err(format!("{k} 不是正整数：{v}")),
            },
        }
    };
    let (w, h) = (positive("width", &anim["width"])?, positive("height", &anim["height"])?);
    positive("frametime", &anim["frametime"])?;
    if !(anim["interpolate"].is_null() || anim["interpolate"].is_boolean()) {
        return Err(format!("interpolate 不是布尔：{}", anim["interpolate"]));
    }
    match &anim["frames"] {
        Value::Null => {}
        Value::Array(list) => {
            for f in list {
                let index = if f.is_object() { &f["index"] } else { f };
                if !matches!(java_int(index), Some(i) if i >= 0) {
                    return Err(format!("frames 里的 {f} 不对"));
                }
                if f.is_object() {
                    positive("time", &f["time"])?;
                }
            }
        }
        v => return Err(format!("frames 不是数组：{v}")),
    }
    let side = img.width.min(img.height);
    let (fw, fh) = match (w, h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, img.height),
        (None, Some(h)) => (img.width, h),
        (None, None) => (side, side),
    };
    if img.width % fw != 0 || img.height % fh != 0 {
        return Err(format!("图 {}×{} 不是帧大小 {fw}×{fh} 的整数倍", img.width, img.height));
    }
    Ok(Some((fw, fh)))
}

/// 横着排的动画帧（帧宽小于图宽）照 26.3 `SpriteContents` 的帧序（先横后竖）改成竖着一列，`animation.height` 写成帧高、去掉
/// `width`，后面按竖排切。
fn stack_frames(img: Rgba, meta: &Value, (fw, fh): (u32, u32)) -> (Rgba, Value) {
    let mut meta = meta.clone();
    meta["animation"]["height"] = fh.into();
    if let Some(a) = meta["animation"].as_object_mut() {
        a.remove("width");
    }
    if fw == img.width {
        return (img, meta);
    }
    let (nx, n) = (img.width / fw, (img.width / fw) * (img.height / fh));
    let mut pixels = Vec::with_capacity((fw * fh * n * 4) as usize);
    for i in 0..n {
        let (ox, oy) = (i % nx * fw, i / nx * fh);
        for y in 0..fh {
            for x in 0..fw {
                pixels.extend(img.get(ox + x, oy + y));
            }
        }
    }
    (Rgba { width: fw, height: fh * n, pixels }, meta)
}

fn pack_texture(name: String, img: Rgba, meta: &Value) -> Packed {
    let anim = &meta["animation"];
    let t = &meta["texture"];
    let h = if anim.is_object() { anim["height"].as_u64().map_or(img.width.min(img.height), |h| h as u32) } else { img.height };
    let frames = (img.height / h.max(1)).max(1);
    let alpha = img.pixels.chunks_exact(4).map(|p| p[3]).collect();
    let mut p = Packed {
        tex: Tex { layer: 0, scale: [1.0; 2], w: img.width, h, frames, alpha },
        small: Vec::new(),
        big: Vec::new(),
        order: Vec::new(),
        interpolate: anim["interpolate"].as_bool().unwrap_or(false),
        name,
    };
    if img.width == 16 && h == 16 {
        let strategy = match t["mipmap_strategy"].as_str() {
            Some("mean") => Strategy::Mean,
            Some("cutout") => Strategy::Cutout,
            Some("strict_cutout") => Strategy::Strict,
            Some("dark_cutout") => Strategy::Dark,
            _ => Strategy::Auto,
        };
        let bias = t["alpha_cutoff_bias"].as_f64().unwrap_or(0.0) as f32;
        let item = p.name.starts_with("item/");
        p.small = (0..frames).map(|f| mip::chain(mip::frame(&img, 16, f), strategy, bias, item)).collect();
        let time = java_int(&anim["frametime"]).map_or(1, |t| t as u32);
        p.order = match anim["frames"].as_array() {
            Some(a) => a
                .iter()
                .map(|f| match f.is_object() {
                    false => (java_int(f).unwrap_or(0) as u32, time),
                    true => (java_int(&f["index"]).unwrap_or(0) as u32, java_int(&f["time"]).map_or(time, |t| t as u32)),
                })
                .filter(|f| f.0 < frames)
                .collect(),
            None => (0..frames).map(|i| (i, time)).collect(),
        };
    } else {
        // 大图放进 64×64 的左上角；比 64 还大的隔点取样。
        let k = img.width.max(h).div_ceil(64);
        let (w, h) = (img.width / k, h / k);
        p.big = vec![0u8; 64 * 64 * 4];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * 64 + x) * 4) as usize;
                p.big[i..i + 4].copy_from_slice(&img.get(x * k, y * k));
            }
        }
        p.tex.scale = [w as f32 / 64.0, h as f32 / 64.0];
    }
    p
}

/// 读 json；模组 jar 里的文件可能带 UTF-8 BOM。
pub(crate) fn parse_json(b: &[u8]) -> Value {
    serde_json::from_slice(modjar::strip_bom(b)).unwrap_or(Value::Null)
}

/// 用到的模型引用的全部贴图名。
pub(crate) fn used_textures(models: &Models) -> HashSet<String> {
    let mut used = HashSet::new();
    for n in models.0.keys() {
        for k in models.chain(n).flat_map(|m| m.texture_keys()) {
            used.extend(models.texture(n, k).map(|t| t.0));
        }
    }
    used
}

/// 按顺序读这些贴图，最后接上缺失贴图（[`model::MISSING`]）。模组 jar 里找不到的贴图写一条含贴图名的警告（用到它的模组
/// 模型的面画成缺失贴图）。
pub(crate) fn load_textures(jar: &Jar, names: Vec<String>) -> Vec<Packed> {
    let mut packed: Vec<Packed> = names
        .into_par_iter()
        .map_init(
            || jar.another(),
            |j, n| {
                // 竖长的图（雨、雪 64×256）切成一段一段 64×64，名字带 |0..|3
                if let Some((file, k)) = n.split_once('|') {
                    let img = j.texture(file).ok()?;
                    let (w, k) = (img.width, k.parse::<u32>().ok()?);
                    let pixels = (0..w).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| img.get(x, k * w + y)).collect();
                    return Some(pack_texture(n, Rgba { width: w, height: w, pixels }, &Value::Null));
                }
                // 模组流体的贴图（`#s`、`#f0`..`#f3`）
                if let Some((file, part)) = n.split_once('#')
                    && part.starts_with(['s', 'f'])
                {
                    return match fluid_part(j, file, part) {
                        Ok((img, meta)) => Some(pack_texture(n, img, &meta)),
                        Err(why) => {
                            world::log::warn(format!("流体的贴图 {}：{why}，用缺失贴图", crate::resource::full(file)));
                            None
                        }
                    };
                }
                let (file, part) = n.split_once('#').map_or((n.as_str(), None), |(a, b)| (a, b.parse().ok()));
                let mut img = match j.texture(file) {
                    Ok(img) => img,
                    Err(_) => {
                        if model::from_mod_jar(file) {
                            world::log::warn(format!("贴图 {} 找不到，用缺失贴图", crate::resource::full(file)));
                        }
                        return None;
                    }
                };
                if let Some(k) = part {
                    img = quarter(img, k);
                }
                let raw = j.read(&crate::asset_path("textures", file, ".png.mcmeta")).ok();
                if !model::from_mod_jar(file) {
                    return Some(pack_texture(n, img, &raw.map_or(Value::Null, |b| parse_json(&b))));
                }
                // 模组 jar 的贴图：照 26.3 检查 .mcmeta 和帧大小，不合格的当坏贴图，用缺失贴图
                let bad = |why: String| world::log::warn(format!("贴图 {} 坏了（{why}），用缺失贴图", crate::resource::full(file)));
                let meta = match raw.map(|b| serde_json::from_slice::<Value>(modjar::strip_bom(&b))) {
                    None => Value::Null,
                    Some(Ok(v)) if v.is_object() => v,
                    // GsonHelper.parse 要的是对象
                    Some(Ok(v)) => {
                        bad(format!(".png.mcmeta 顶层不是对象：{v}"));
                        return None;
                    }
                    Some(Err(e)) => {
                        bad(format!(".png.mcmeta 读不出来：{e}"));
                        return None;
                    }
                };
                match texture_fits(&img, &meta) {
                    Err(why) => {
                        bad(why);
                        None
                    }
                    Ok(None) => Some(pack_texture(n, img, &meta)),
                    Ok(Some(frame)) => {
                        let (img, meta) = stack_frames(img, &meta, frame);
                        Some(pack_texture(n, img, &meta))
                    }
                }
            },
        )
        .flatten()
        .collect();
    packed.push(pack_texture(model::MISSING.to_string(), model::missing_image(), &Value::Null));
    packed
}

// ---------------- 总流程 ----------------

type ModelKey = (String, i32, i32, bool);

/// 读一批模型，连同它们的父模型。模组 jar 里找不到的模型换成缺失贴图的方块（26.3 `MissingBlockModel`），写一条含模型名的
/// 警告；原版命名空间的照旧当空模型。
pub(crate) fn load_models(jar: &Jar, first: impl Iterator<Item = String>) -> Models {
    let mut models = Models::default();
    let mut seen = HashSet::new();
    let mut absent = HashSet::new();
    let mut want: Vec<String> = first.collect();
    loop {
        read_models(jar, &mut models, &mut seen, &mut absent, want);
        let looped = !drop_cycles(&mut models).is_empty();
        let orphans = !fix_mod_parents(&mut models, &absent).is_empty();
        if !looped && !orphans {
            return models;
        }
        // 换上的缺失模型可能还没读
        want = vec![model::MISSING_MODEL.to_string()];
    }
}

/// 照 26.3 `ModelDiscovery`（找不到的模型一律是 `missingModel`，不分命名空间）：模组 jar 的模型的父模型找不到（`absent` 里
/// 原版命名空间读不到的，或者 `builtin/generated` 以外的 `builtin/` 名字）时，父模型换成缺失模型，写一条含两个名字的警告。
/// 原版命名空间的模型照旧（D9：不改现有的画面）。返回改过的模型名。
fn fix_mod_parents(models: &mut Models, absent: &HashSet<String>) -> Vec<String> {
    let mut fixed = Vec::new();
    for (n, m) in models.0.iter_mut().filter(|(n, _)| model::from_mod_jar(n)) {
        let Some(p) = m.parent.as_deref() else { continue };
        let builtin = p.starts_with("builtin/") && p != "builtin/generated" && p != model::MISSING_MODEL;
        if builtin || absent.contains(p) {
            world::log::warn(format!("模型 {} 的父模型 {} 找不到，用缺失模型", crate::resource::full(n), crate::resource::full(p)));
            m.parent = Some(model::MISSING_MODEL.to_string());
            fixed.push(n.clone());
        }
    }
    fixed
}

/// 缺失贴图的方块，照 26.3 `MissingCuboidModel.missingModel`：没有父模型，一个整格方块，六个面（各自按本面剔除）都用贴图位
/// `#missingno`，`particle` 引用它。子模型（父模型找不到时父模型换成它）写的 `all` 之类的贴图盖不到这个位上。
fn missing_model() -> RawModel {
    let face = |d: &str| (d.to_string(), serde_json::json!({ "texture": "#missingno", "cullface": d, "uv": [0, 0, 16, 16] }));
    let faces: serde_json::Map<String, Value> = ["down", "up", "north", "south", "west", "east"].into_iter().map(face).collect();
    model::parse(&serde_json::json!({
        "textures": { "missingno": model::MISSING, "particle": "#missingno" },
        "elements": [{ "from": [0, 0, 0], "to": [16, 16, 16], "faces": faces }]
    }))
}

/// 照 26.3 `ModelDiscovery.resolve`：父模型链成环（或者接到环上）的模型丢掉，写一条 `Model {} ignored due to cyclic
/// dependency` 那样的警告；用到它的地方是缺失模型（`ModelBakery` 的 `getOrDefault`），所以这里直接换成缺失模型。返回换掉的名字。
fn drop_cycles(models: &mut Models) -> Vec<String> {
    let mut looped: Vec<String> = models
        .0
        .keys()
        .filter(|n| {
            let mut on = HashSet::new();
            let mut cur = Some(n.as_str());
            while let Some(c) = cur {
                if !on.insert(c) {
                    return true;
                }
                cur = models.0.get(c).and_then(|m| m.parent.as_deref());
            }
            false
        })
        .cloned()
        .collect();
    looped.sort();
    for n in &looped {
        world::log::warn(format!("模型 {} 的父模型成环，画成缺失贴图的方块", crate::resource::full(n)));
        models.0.insert(n.clone(), missing_model());
    }
    looped
}

/// 读 `want` 里的模型和它们的父模型，放进 `models`。`seen` 是读过的名字。
/// 原版命名空间里读不到的记进 `absent`（当空模型）。
fn read_models(jar: &Jar, models: &mut Models, seen: &mut HashSet<String>, absent: &mut HashSet<String>, mut want: Vec<String>) {
    while !want.is_empty() {
        want.retain(|n| !n.is_empty() && (!n.starts_with("builtin/") || n == model::MISSING_MODEL) && seen.insert(n.clone()));
        let got: Vec<(String, Option<RawModel>)> = std::mem::take(&mut want)
            .into_par_iter()
            .map_init(
                || jar.another(),
                |j, n| {
                    let missing = missing_model;
                    if n == model::MISSING_MODEL {
                        return (n, Some(missing()));
                    }
                    let m = match j.read(&crate::asset_path("models", &n, ".json")) {
                        // 模组 jar 的模型引用了不合法的名字（26.3 解析失败）：当作找不到
                        // 模组 jar 的模型 json 坏了（26.3 ModelManager.loadBlockModels 记错误、不收这个模型）：当作找不到
                        Ok(b) if model::from_mod_jar(&n) => match serde_json::from_slice::<Value>(modjar::strip_bom(&b)) {
                            Err(e) => {
                                world::log::warn(format!("模型 {} 读不出来（{e}），画成缺失贴图的方块", crate::resource::full(&n)));
                                missing()
                            }
                            Ok(v) => {
                                let m = model::parse(&v);
                                match m.bad_ref() {
                                    Some(bad) => {
                                        world::log::warn(format!("模型 {} 引用的“{bad}”不是合法的名字，画成缺失贴图的方块", crate::resource::full(&n)));
                                        missing()
                                    }
                                    None => m,
                                }
                            }
                        },
                        Ok(b) => model::parse(&parse_json(&b)),
                        Err(_) if !model::from_mod_jar(&n) => return (n, None),
                        Err(_) => {
                            world::log::warn(format!("模型 {} 找不到，画成缺失贴图的方块", crate::resource::full(&n)));
                            missing()
                        }
                    };
                    (n, Some(m))
                },
            )
            .collect();
        for (n, m) in got {
            let m = m.unwrap_or_else(|| {
                absent.insert(n.clone());
                RawModel::default()
            });
            want.extend(m.parent.clone());
            models.0.insert(n, m);
        }
    }
}

/// 这些模型（真正烘焙的，不含只当父模型的）里模组 jar 的模型引用不到的贴图，一个模型写一条警告（见 [`Models::missing_refs`]）。
pub(crate) fn warn_missing_refs<'a>(models: &Models, tex: &HashMap<String, model::Tex>, names: impl Iterator<Item = &'a String>) {
    let mut names: Vec<&String> = names.filter(|n| model::from_mod_jar(n)).collect();
    names.sort();
    names.dedup();
    for n in names {
        let refs = models.missing_refs(n, tex);
        if !refs.is_empty() {
            world::log::warn(format!("模型 {n} 引用不到这些贴图，用缺失贴图：{}", refs.join("、")));
        }
    }
}

/// 方块 `b` 的方块状态（见 [`states::load`]）。
pub(crate) fn block_states(j: &mut Jar, b: &world::blocks::Block) -> BlockStates {
    states::load(b, j.read(&crate::asset_path("blockstates", b.name, ".json")).ok().as_deref())
}

/// 物品 `name` 的物品模型定义（`assets/<ns>/items/<路径>.json`）。模组命名空间的物品没有定义、定义的 json 坏了、或者用了不认识的
/// 物品模型类型（26.3 `ClientItemInfoLoader` 解析失败、不收）时，照 26.3 `ModelManager.getItemModel`（`getOrDefault(id,
/// missingModels.item())`）用缺失模型，写一条含物品 id 的警告；原版命名空间的照旧（没有就当没有）。
pub(crate) fn item_definition(j: &mut Jar, name: &str) -> Value {
    let missing = |why: String| {
        world::log::warn(format!("物品 {name} {why}，画成缺失贴图的方块"));
        serde_json::json!({ "model": { "type": "minecraft:model", "model": format!("minecraft:{}", model::MISSING_MODEL) } })
    };
    match j.read(&crate::asset_path("items", name, ".json")) {
        Ok(b) if model::from_mod_jar(name) => match serde_json::from_slice::<Value>(modjar::strip_bom(&b)) {
            Err(e) => missing(format!("的物品模型定义读不出来（{e}）")),
            Ok(v) if !known_item_model(&v["model"]) => missing("的物品模型定义里有不认识的写法".into()),
            Ok(v) => v,
        },
        Ok(b) => parse_json(&b),
        Err(_) if model::from_mod_jar(name) => missing("没有物品模型定义".into()),
        Err(_) => Value::Null,
    }
}

/// 物品模型（`ItemModel.Unbaked`）的类型都认得：26.3 `ItemModels.ID_MAPPER` 的 8 种和 NeoForge 26.3 `ClientNeoForgeMod` 注册的
/// `neoforge:trimmed_armor`、`neoforge:fluid_container`；`select`、`range_dispatch`、`condition`、`composite` 往里查。
///
/// 已知偏差（统一审查第 3 轮 A23）：只查到类型这一层。类型认得、内部字段不对的（`select` 等缺 `property` 或 `property` 不认识，
/// `special` 缺 `model.type`/`base` 或特殊模型类型不认识，`tints` 里有不认识的类型，`model` 不是合法的 id）26.3 解析失败、不收，
/// 这里照样收下。
fn known_item_model(v: &Value) -> bool {
    let t = v["type"].as_str().unwrap_or("");
    let t = if t.contains(':') { t.to_string() } else { format!("minecraft:{t}") };
    let all = |list: &Value, key: &str| list.as_array().is_some_and(|a| a.iter().all(|c| known_item_model(&c[key])));
    let fallback = |v: &Value| v["fallback"].is_null() || known_item_model(&v["fallback"]);
    match t.as_str() {
        "minecraft:model" => v["model"].is_string(),
        "minecraft:empty" | "minecraft:special" | "minecraft:bundle/selected_item" | "neoforge:trimmed_armor" | "neoforge:fluid_container" => true,
        "minecraft:composite" => v["models"].as_array().is_some_and(|a| a.iter().all(known_item_model)),
        "minecraft:select" => all(&v["cases"], "model") && fallback(v),
        "minecraft:range_dispatch" => all(&v["entries"], "model") && fallback(v),
        "minecraft:condition" => known_item_model(&v["on_true"]) && known_item_model(&v["on_false"]),
        _ => false,
    }
}

/// 风吹、脚踩会动的：地上的花草庄稼（贴地的苔藓、落叶、睡莲不算）。
fn sways(b: &world::blocks::Block) -> bool {
    const STIFF: [&str; 11] = ["azalea", "flowering_azalea", "leaf_litter", "pink_petals", "wildflowers", "lily_pad", "cactus_flower", "red_mushroom", "brown_mushroom", "nether_wart", "sea_pickle"];
    b.is("VegetationBlock") && !STIFF.contains(&b.name)
}

/// 烘焙全部方块和物品。`extra`：另外要放进 16×16 数组的贴图（挖掘裂纹），按顺序排在最前面。
pub fn bake(jar: &Jar, extra: &[String]) -> Result<Baked, Error> {
    bake_with_fluids(jar, extra, &|_| None)
}

/// 同 [`bake`]，另外给模组流体的画面：按编号（`State::liquid`）给贴图，None = 没登记，写警告、用缺失贴图。
pub fn bake_with_fluids(jar: &Jar, extra: &[String], fluids: &dyn Fn(u8) -> Option<FluidSprites>) -> Result<Baked, Error> {
    bake_with(jar, extra, fluids, Foliage::default())
}

/// 花草树叶要不要活动的画法，默认照原版（openspec 变更 trees-mod，design.md D4）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Foliage {
    /// 树叶拼成实心芯加叶片。
    pub shell: bool,
    /// 花草会摆、踩得倒。
    pub sway: bool,
}

/// 同 [`bake_with_fluids`]，另外给花草树叶的画法。
pub fn bake_with(jar: &Jar, extra: &[String], fluids: &dyn Fn(u8) -> Option<FluidSprites>, foliage: Foliage) -> Result<Baked, Error> {
    let r = reg();
    let fluids: Vec<Option<FluidSprites>> = (world::blocks::FIRST_MOD as usize..r.fluids.len()).map(|k| fluids(k as u8)).collect();
    for (d, _) in r.fluids[world::blocks::FIRST_MOD as usize..].iter().zip(&fluids).filter(|(_, f)| f.is_none()) {
        world::log::warn(format!("流体 {} 没有登记画面，用缺失贴图", d.source));
    }
    // 流体的贴图接在后面，不动 `extra` 里写死的层号
    let mut extra = extra.to_vec();
    for n in fluids.iter().flatten().flat_map(FluidSprites::names) {
        if !extra.contains(&n) {
            extra.push(n);
        }
    }
    let extra = &extra[..];
    // 模组流体的方块画的是流体面，没有方块状态文件
    let mod_fluid = |b: &world::blocks::Block| r.state(b.base).liquid >= world::blocks::FIRST_MOD;
    let states: Vec<BlockStates> = r
        .blocks
        .par_iter()
        .map_init(|| jar.another(), |j, b| if mod_fluid(b) { BlockStates { multi: false, parts: Vec::new(), variant_parts: 0 } } else { block_states(j, b) })
        .collect();
    let (items, held): (Vec<Vec<ItemPart>>, Vec<Option<(Vec<ItemPart>, bool)>>) = r
        .items
        .par_iter()
        .map_init(
            || jar.another(),
            |j, i| item_contexts(&item_definition(j, i.name)["model"]),
        )
        .unzip();
    // 手上另有样子的：(物品下标, 地上也用它)
    let held_of: Vec<(usize, bool)> = held.iter().enumerate().filter_map(|(i, h)| h.as_ref().map(|h| (i, h.1))).collect();
    let held: Vec<Vec<ItemPart>> = held.into_iter().flatten().map(|h| h.0).collect();
    let variants = || states.iter().flat_map(|s| &s.parts).flat_map(|p| &p.1);
    let alt_models = visual::alt_models();
    let models = load_models(jar, variants().map(|v| v.model.clone()).chain(alt_models.iter().cloned()).chain(items.iter().chain(&held).flatten().flat_map(|p| p.model.iter().chain(&p.base).cloned())));

    // 贴图：用到的全部模型引用的 + 特殊模型的。
    let mut used = used_textures(&models);
    used.extend(r.specials.iter().flatten().map(|s| s.tex.to_string()));
    let mut names: Vec<String> = used.into_iter().filter(|n| !extra.contains(n) && n != model::MISSING).collect();
    names.sort();
    let packed = load_textures(jar, extra.iter().cloned().chain(names).collect());
    let mut tex = HashMap::new();
    let (mut layers, mut big, mut animations) = (Vec::new(), Vec::new(), Vec::new());
    for mut p in packed {
        if p.big.is_empty() {
            p.tex.layer = layers.len() as u32;
            layers.push(p.small[p.order.first().map_or(0, |o| o.0) as usize].clone());
            let total: u64 = p.order.iter().map(|o| o.1 as u64).sum();
            if p.order.len() > 1 && total > 0 {
                animations.push(Animation { layer: p.tex.layer, frames: p.small, order: p.order, interpolate: p.interpolate, total });
            }
        } else {
            p.tex.layer = BIG | big.len() as u32;
            big.push(p.big);
        }
        tex.insert(p.name, p.tex);
    }

    // 颜色（平原：温度 0.8，降水 0.4）。
    let mut j = jar.another();
    let maps = [j.texture("colormap/grass")?, j.texture("colormap/foliage")?];
    let colormaps = [0, 1].map(|i| maps[i].pixels.chunks_exact(4).map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect());
    let plant = |(t, d): (f32, f32)| [0, 1].map(|i| pack_rgb(crate::grass_color(&maps[i], t, d)));
    let plains = plant((0.8, 0.4));
    let dry = j.texture("colormap/dry_foliage").map_or(WHITE, |c| pack_rgb(crate::grass_color(&c, 0.8, 0.4)));
    let colors = Colors { grass: plains[0], foliage: plains[1], dry };

    let keys: HashSet<ModelKey> = variants().map(|v| (v.model.clone(), v.x, v.y, v.uvlock)).collect();
    warn_missing_refs(&models, &tex, keys.iter().map(|k| &k.0).chain(alt_models.iter()).chain(items.iter().chain(&held).flatten().filter_map(|p| p.model.as_ref())));
    let baked: HashMap<ModelKey, Vec<ModelQuad>> = keys
        .into_par_iter()
        .map(|k| {
            let q = model::bake(&models, &tex, &k.0, k.1, k.2, k.3);
            (k, q)
        })
        .collect();

    let missing = tex[model::MISSING].layer;
    let fluid_looks: Vec<world::visual::FluidLook> = fluids
        .iter()
        .map(|f| {
            let layer = |n: String| tex.get(&n).map(|t| t.layer);
            let Some(f) = f else { return world::visual::FluidLook { still: missing, flowing: missing, whole: true, overlay: None, tint: [1.0; 3] } };
            let one = |n: &str| layer(format!("{}#s", model::strip(n))).unwrap_or(missing);
            // 四块是同一个文件切的，有就都有，层号连着
            let flowing = f.flow_names().next().and_then(layer);
            world::visual::FluidLook {
                still: one(&f.still),
                flowing: flowing.unwrap_or(missing),
                whole: flowing.is_none(),
                overlay: f.overlay.as_deref().map(one),
                tint: f.tint.map_or([1.0; 3], |c| linear((c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff)),
            }
        })
        .collect();

    // 模组流体的材质排在最前面（着色器按编号直接查，不去重）
    let mut out = Out { materials: world::visual::fluid_materials(&fluid_looks), ..Default::default() };
    let mut looks = vec![Look::None];
    let mut of_state = vec![0u32; r.states.len()];
    let mut particle = vec![(0u32, WHITE); r.states.len()];
    for (id, s) in r.states.iter().enumerate().filter(|(_, s)| s.liquid >= world::blocks::FIRST_MOD) {
        particle[id].0 = fluid_looks[(s.liquid - world::blocks::FIRST_MOD) as usize].still;
    }
    // 各方块的状态先各自算好样子（`draft_block`，按方块并行），再按方块、状态的顺序登记进输出表（单线程）：
    // 登记的先后和逐个状态边算边登记时一样，四边形、材质、模型的下标都不变。启动时要等它，单线程算要将近一秒。
    let draft_block = |b: &world::blocks::Block, bs: &BlockStates| -> BlockDraft {
        // 同一个方块里，(选中的部分, 染色, 自发光, 整格碰撞, 特殊模型) 一样的状态共用一份。
        let mut cache: HashMap<(Vec<usize>, [u32; 2], bool, bool, u16), u32> = HashMap::new();
        let mut vals = vec![0usize; b.props.len()];
        let mut d = BlockDraft { which: Vec::with_capacity(b.count as usize), particle: Vec::with_capacity(b.count as usize), drafts: Vec::new() };
        for k in 0..b.count {
            let id = b.base + k;
            let st = r.state(id);
            let mut rest = k as usize;
            for (v, p) in vals.iter_mut().zip(&b.props).rev() {
                *v = rest % p.values.len();
                rest /= p.values.len();
            }
            let hit = bs.matching(&vals);
            let tint = |i: i32| colors.tint(r, id, i);
            d.particle.push(
                hit.first()
                    .and_then(|&i| bs.parts[i].1.first())
                    .and_then(|v| models.texture(&v.model, "particle").and_then(|(t, _)| tex.get(&t)))
                    // 原版 TerrainParticle：草方块的碎屑不染色。
                    .map(|t| (t.layer, if b.name == "grass_block" { WHITE } else { tint(0) & WHITE })),
            );
            let full = st.flag(flag::COLLISION_FULL);
            let sway = if foliage.sway && sways(b) {1 + r.is(id, "half", "upper") as u32 } else { 0 };
            let key = (hit, [tint(0), tint(1)], st.light > 0, full, st.special);
            if let Some(&i) = cache.get(&key) {
                d.which.push(i);
                continue;
            }
            let model_of = |v: &Variant| &baked[&(v.model.clone(), v.x, v.y, v.uvlock)];
            let flat_of = |v: &Variant| st.light > 0 || models.chain(&v.model).find_map(|m| m.ao) == Some(false);
            let cube = (key.0.len() == 1 && st.special == 0 && b.offset == 0)
                .then(|| bs.parts[key.0[0]].1.iter().map(|v| as_cube(model_of(v), flat_of(v), &tint).map(|c| (v.weight, c))).collect::<Option<Vec<_>>>())
                .flatten()
                .map(|c| Draft::Cube(fold_random(&c).map_or(c, |m| vec![(1, m)])));
            let draft = cube.unwrap_or_else(|| {
                let parts = key
                    .0
                    .iter()
                    .map(|&i| {
                        bs.parts[i]
                            .1
                            .iter()
                            .map(|v| {
                                let flat = flat_of(v);
                                let qs = model_of(v)
                                    .iter()
                                    .map(|q| {
                                        let mut f = final_quad(q, tint(q.tint), flat);
                                        let edge = if q.dir % 2 == 0 { 1.0 } else { 0.0 };
                                        if plane(&f).is_some_and(|p| full || (p - edge).abs() < 1e-4) {
                                            f.flags |= qflag::CUBIC;
                                        }
                                        f.flags |= sway << qflag::SWAY;
                                        (f, q.cull)
                                    })
                                    .collect();
                                (v.weight, VariantQuads::new(qs, b.offset != 0))
                            })
                            .collect()
                    })
                    .collect();
                let special = (st.special != 0).then(|| special_quads(r, &tex, st.special));
                Draft::Parts { multi: bs.multi_at(&key.0), parts, special }
            });
            let i = d.drafts.len() as u32;
            cache.insert(key, i);
            d.which.push(i);
            d.drafts.push(draft);
        }
        d
    };
    let blocks: Vec<(&world::blocks::Block, &BlockStates)> = r.blocks.iter().zip(&states).collect();
    let mut variant_models: HashMap<VariantQuads, u32, std::hash::BuildHasherDefault<Passed>> = HashMap::default();
    let mut register = |chunk: &[(&world::blocks::Block, &BlockStates)], drafted: Vec<BlockDraft>| {
        for (&(b, _), d) in chunk.iter().zip(drafted) {
            let offset = b.offset != 0;
            let ls: Vec<u32> = d
                .drafts
                .into_iter()
                .map(|draft| {
                    let look = match draft {
                        Draft::Cube(list) => {
                            let list: Vec<(u32, [u16; 6])> = list.into_iter().map(|(w, m)| (w, m.map(|m| out.material(m)))).collect();
                            Look::Cube(Choice { total: list.iter().map(|l| l.0).sum(), list })
                        }
                        Draft::Parts { multi, parts: drafted, special } => {
                            let mut parts = Vec::new();
                            for variants in drafted {
                                // 每个变体都登记模型，空的也登记（和逐个算时一样）
                                // 一样的变体登记出来是同一个模型，四边形也都已经在表里：直接用上次的
                                let list: Vec<(u32, u32)> = variants
                                    .into_iter()
                                    .map(|(w, v)| {
                                        if let Some(&m) = variant_models.get(&v) {
                                            // 缓存的键要涵盖 entry() 的全部输入：给 entry 加了参数而没加进 VariantQuads，这里会对不上
                                            #[cfg(debug_assertions)]
                                            {
                                                let es: Vec<Entry> = v.qs.iter().map(|&(f, cull)| entry(&mut out, f, cull, offset)).collect();
                                                assert_eq!(out.model(es), m, "变体缓存给的模型和逐个登记的不一样");
                                            }
                                            return (w, m);
                                        }
                                        let es = v.qs.iter().map(|&(f, cull)| entry(&mut out, f, cull, offset)).collect();
                                        let m = out.model(es);
                                        variant_models.insert(v, m);
                                        (w, m)
                                    })
                                    .collect();
                                if list.iter().any(|l| !out.models[l.1 as usize].is_empty()) {
                                    parts.push(Choice { total: list.iter().map(|l| l.0).sum(), list });
                                }
                            }
                            if let Some(qs) = special {
                                let es = qs.into_iter().map(|q| entry(&mut out, q, NONE, offset)).collect();
                                parts.push(Choice { total: 1, list: vec![(1, out.model(es))] });
                            }
                            if parts.is_empty() { Look::None } else { Look::Parts { multi, parts } }
                        }
                    };
                    if matches!(look, Look::None) {
                        0
                    } else {
                        looks.push(look);
                        looks.len() as u32 - 1
                    }
                })
                .collect();
            for (k, (&i, p)) in d.which.iter().zip(d.particle).enumerate() {
                let id = (b.base as usize) + k;
                of_state[id] = ls[i as usize];
                if let Some(p) = p {
                    particle[id] = p;
                }
            }
        }
    };
    // 流水线：这一批在本线程登记的同时，下一批交给线程池去算
    let draft_chunk = |chunk: &[(&world::blocks::Block, &BlockStates)]| -> Vec<BlockDraft> { chunk.par_iter().map(|&(b, bs)| draft_block(b, bs)).collect() };
    let chunks: Vec<_> = blocks.chunks(256).collect();
    let mut next = chunks.first().map(|c| draft_chunk(c));
    for (i, chunk) in chunks.iter().enumerate() {
        let cur = next.take().expect("上一轮算好了这一批");
        let ((), n) = rayon::join(|| register(chunk, cur), || chunks.get(i + 1).map(|c| draft_chunk(c)));
        next = n;
    }

    // 圆枝干、树叶片
    let layer = |n: String| tex.get(&n).map_or(0, |t| t.layer);
    let barks: Vec<Bark> = branch::WOODS
        .iter()
        .map(|(w, _)| {
            let top = layer(format!("block/{w}_log_top"));
            Bark { side: layer(format!("block/{w}_log")), top, core: tex.get(&format!("block/stripped_{w}_log")).map_or(top, |t| t.layer) }
        })
        .collect();
    let branches = out.quads.len() as u32;
    out.quads.extend(branch::quads(&barks));
    looks.push(Look::Branch);
    let mut cards = vec![u32::MAX; r.blocks.len()];
    let mut far_cubes = vec![None; r.blocks.len()];
    let mut leaf_tints = vec![0; r.blocks.len()];
    for (i, b) in r.blocks.iter().enumerate() {
        if let Some(w) = branch::of(b.base) {
            for s in b.base..b.base + b.count {
                (of_state[s as usize], particle[s as usize]) = (looks.len() as u32 - 1, (barks[w.wood as usize].side, WHITE));
            }
        } else if b.is("LeavesBlock")
            && let Look::Cube(c) = &looks[of_state[b.base as usize] as usize]
        {
            let solid = |f: u32| f & !mflag::CUTOUT | mflag::LEAF;
            leaf_tints[i] = colors.tint(r, b.base, 0);
            if !foliage.shell {
                far_cubes[i] = Some(c.list[0].1.map(|m| {
                    let near = out.materials[m as usize];
                    out.material(Material { flags: solid(near.flags), ..near })
                }));
                continue;
            }
            for (_, m) in &c.list {
                for &m in m {
                    let f = &mut out.materials[m as usize].flags;
                    *f = solid(*f);
                }
            }
            cards[i] = out.quads.len() as u32;
            let l = out.materials[c.list[0].1[2] as usize].base;
            out.quads.extend(visual::leaf_cards(l, leaf_tints[i]));
        }
    }
    let roofs = roofs(&mut out, &looks, &of_state, &particle);

    let item_tint = |v: &Value| match strip(v["type"].as_str().unwrap_or("")) {
        "constant" => v["value"].as_i64().map_or(WHITE, from_argb),
        "grass" => colors.grass,
        _ => v["default"].as_i64().map_or(WHITE, from_argb),
    };
    // 模组按内容选的模型：tintindex 0、1 先烘成记号色，画的时候换成那件物品自己的颜色
    let modded: HashSet<&String> = visual::modded().iter().collect();
    let marks = |m: &String| {
        if modded.contains(m) {
            [visual::MAIN_MARK, visual::ACCENT_MARK].map(|c| serde_json::json!({ "type": "constant", "value": c })).to_vec()
        } else if m == "tavern/block/mixology/signature_cocktail" {
            // 森罗酒馆特调鸡尾酒：tintindex 0 烘成记号色，画的时候换成调出来的颜色
            vec![serde_json::json!({ "type": "constant", "value": visual::MAIN_MARK })]
        } else if m.starts_with("cc/item/pocket_computer_advanced_") {
            // CC 口袋电脑的灯（第三层）：没有升级时是 Colour.BLACK
            vec![serde_json::json!({ "type": "constant", "value": -1 }), serde_json::json!({ "type": "constant", "value": -1 }), serde_json::json!({ "type": "constant", "value": 0xFF11_1111u32 })]
        } else if m.starts_with("grilling/item/seasoning_") {
            // 森罗烧烤调料瓶：tintindex 0..15（每样调料两层）烘成记号色，画的时候换成那样调料的颜色
            (0..16).map(|i| serde_json::json!({ "type": "constant", "value": world::food::SPICE_MARK + i * 0x010001 })).collect()
        } else {
            Vec::new()
        }
    };
    let alts: Vec<Vec<ItemPart>> = alt_models.iter().map(|m| vec![ItemPart { model: Some(m.clone()), base: None, shift: [0.0; 3], tints: marks(m) }]).collect();
    let mut item_looks = Vec::with_capacity(items.len() + alts.len());
    let held_blocks = held_of.iter().map(|&(i, _)| r.items[i].block);
    let all: Vec<_> = r.items.iter().map(|i| i.block).zip(&items).chain(alts.iter().map(|a| (None, a))).chain(held_blocks.zip(&held)).collect();
    // 各物品的样子先并行算好，四边形再按顺序登记（和方块一样，登记的先后不变）
    let drafted: Vec<(ItemLook, Vec<Quad>)> = all.par_iter().map(|&(block, parts)| {
        let mut look = ItemLook { side_light: true, ..Default::default() };
        let mut quads: Vec<Quad> = Vec::new();
        if let Some(n) = parts.first().and_then(|p| p.model.as_ref().or(p.base.as_ref())) {
            let d = |k: &str| models.display(n, k);
            look.side_light = models.chain(n).find_map(|m| m.side_light).unwrap_or(true);
            look.gui = d("gui").unwrap_or_default();
            look.ground = d("ground").unwrap_or_default();
            look.fixed = d("fixed").unwrap_or_default();
            let pair = |k: &str| {
                let right = d(&format!("{k}_righthand")).unwrap_or_default();
                [right, d(&format!("{k}_lefthand")).unwrap_or(right)]
            };
            look.first = pair("firstperson");
            look.third = pair("thirdperson");
        }
        for p in parts {
            let start = quads.len();
            if let Some(n) = &p.model {
                let tint = |i: i32| if i >= 0 && i & model::FIXED_TINT != 0 { fixed_tint(i) } else { p.tints.get(i.max(0) as usize).filter(|_| i >= 0).map_or(WHITE, &item_tint) };
                if models.generated(n) {
                    for i in 0.. {
                        let Some(t) = models.texture(n, &format!("layer{i}")).and_then(|(t, _)| tex.get(&t)) else { break };
                        extrude(t, tint(i), &mut quads);
                        look.flat.push((t.layer, tint(i)));
                    }
                } else {
                    quads.extend(model::bake(&models, &tex, n, 0, 0, false).iter().map(|q| final_quad(q, tint(q.tint), true)));
                }
            } else if let Some(b) = block {
                let block = &r.blocks[b as usize];
                // 特殊模型：用方块朝南（潜影盒朝上）时的样子。
                let id = r.with(block.base, "facing", if block.is("ShulkerBoxBlock") { "up" } else { "south" });
                quads.extend(special_quads(r, &tex, r.state(id).special));
            }
            for q in &mut quads[start..] {
                q.pos = q.pos.map(|v| std::array::from_fn(|i| v[i] + p.shift[i]));
            }
        }
        (look, quads)
    }).collect();
    for (mut look, quads) in drafted {
        look.quads = quads.into_iter().map(|q| out.quad(q)).collect();
        item_looks.push(look);
    }

    let held_looks = item_looks.split_off(items.len() + alts.len());
    let alts = item_looks.split_off(items.len());
    let mut held = vec![0u32; items.len()];
    for (k, &(i, ground)) in held_of.iter().enumerate() {
        held[i] = (k as u32 + 1) | (ground as u32) << 31;
    }
    let turning = ["compass", "clock"].map(|n| r.items.iter().position(|i| i.name == n).map_or(u16::MAX, |i| i as u16));
    let extra = extra.iter().filter_map(|n| tex.get(n).map(|t| (n.clone(), (t.layer, t.scale)))).collect();
    let visuals = Visuals {
        far_water: out.material(Material { base: WATER_LAYER, overlay: u32::MAX, flags: mflag::TINT_BASE | mflag::FAR_WATER | 3 << mflag::CLIMATE, tint: linear(0xe4763f) }),
        roofs,
        fluids: fluid_looks,
        plains,
        colormaps,
        quads: out.quads,
        materials: out.materials,
        models: out.models,
        looks,
        of_state,
        particle,
        items: item_looks,
        skip: visual::skip_table(),
        branches,
        cards,
        shell: foliage.shell,
        far_cubes,
        leaf_tints,
        alts,
        held,
        held_looks,
        turning,
    };
    // 这些只在烘焙时用：几百 MB、几十万个小块，放到后台线程去还，启动不等它（在这里还要约 270 ms）
    drop(chunks);
    drop(blocks);
    std::thread::spawn(move || drop((states, items, models, tex, baked, variant_models, out.quad_ids, out.quad_clash, out.model_ids)));
    Ok(Baked { visuals, layers, big, animations, extra })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 第 i 个各不相同的四边形（位置、贴图层都跟着 i 变）。
    fn nth_quad(i: u32) -> Quad {
        let f = i as f32;
        Quad { pos: [[f, 0.0, 0.0], [f, 1.0, 0.0], [f, 1.0, 1.0], [f, 0.0, 1.0]], uv: [[0.0; 2]; 4], layer: i, flags: i & 7, tint: WHITE, pad: 0 }
    }

    /// 四边形去重表只存 32 位哈希：哈希撞了的走备用表，去重结果仍按完整字节，下标按第一次出现的顺序。
    #[test]
    fn quad_table_dedups_by_bytes_even_when_hashes_clash() {
        let n = 400_000;
        let mut out = Out::default();
        for i in 0..n {
            assert_eq!(out.quad(nth_quad(i)), i, "新的四边形接在最后");
        }
        // 几十万个 32 位哈希里必然有撞的（生日问题），先确认备用表真的用上了，不然这个测试守不住它
        assert!(!out.quad_clash.is_empty(), "这组输入没有撞哈希，测不到备用表");
        for i in (0..n).rev() {
            assert_eq!(out.quad(nth_quad(i)), i, "已有的四边形找回原来的下标");
        }
        assert_eq!(out.quads.len(), n as usize);
        assert!(out.quads.iter().enumerate().all(|(i, q)| quad_bytes(q) == quad_bytes(&nth_quad(i as u32))));
    }

    /// 变体缓存的键：四边形字节、剔除方向、要不要随机偏移，任何一样不同都不能算同一个。
    #[test]
    fn variant_key_compares_quads_cull_and_offset() {
        let qs = || vec![(nth_quad(1), 2u8), (nth_quad(2), NONE)];
        let a = VariantQuads::new(qs(), false);
        let same = VariantQuads::new(qs(), false);
        assert!(a == same && a.hash == same.hash);
        assert!(a != VariantQuads::new(qs(), true), "偏移不同");
        let mut cull = qs();
        cull[0].1 = 3;
        assert!(a != VariantQuads::new(cull, false), "剔除方向不同");
        let mut quad = qs();
        quad[1].0.tint = 0x123456;
        assert!(a != VariantQuads::new(quad, false), "四边形不同");
        assert!(a != VariantQuads::new(qs()[..1].to_vec(), false), "个数不同");
    }

    /// 模组模型里不合法的引用（本项目内部的 `|k`、`#k` 记号、大写）认得出来（统一审查第 1 轮 A3）。
    #[test]
    fn bad_refs_in_mod_models() {
        assert!(model::valid_id("rmc_test_a:block/x") && model::valid_id("block/x") && model::valid_id(":block/x"));
        for bad in ["rmc_test_a:block/x|99", "rmc_test_a:block/x#2", "rmc_test_a:Block/X", "a b:c"] {
            assert!(!model::valid_id(bad), "{bad}");
        }
        let m = model::parse(&serde_json::json!({"parent": "block/cube_all", "textures": {"all": "rmc_test_a:block/x|99", "side": "#all"}}));
        assert_eq!(m.bad_ref(), Some("rmc_test_a:block/x|99"));
        let m = model::parse(&serde_json::json!({"parent": "block/cube_all", "textures": {"all": "rmc_test_a:block/x", "side": "#all"}}));
        assert_eq!(m.bad_ref(), None);
        let m = model::parse(&serde_json::json!({"parent": "rmc_test_a:Block/P"}));
        assert_eq!(m.bad_ref(), Some("rmc_test_a:Block/P"));
    }

    /// 父模型链成环的、接到环上的模型换成缺失模型，写警告；不成环的不动（统一审查第 1 轮 A7，照 26.3 `ModelDiscovery`）。
    #[test]
    fn cyclic_parents_dropped() {
        let parented = |p: &str| model::parse(&serde_json::json!({ "parent": p, "textures": { "all": "rmc_test_a:block/x" } }));
        let mut models = Models::default();
        models.0.insert("rmc_test_a:block/a".into(), parented("rmc_test_a:block/b"));
        models.0.insert("rmc_test_a:block/b".into(), parented("rmc_test_a:block/a"));
        models.0.insert("rmc_test_a:block/c".into(), parented("rmc_test_a:block/a"));
        models.0.insert("rmc_test_a:block/self".into(), parented("rmc_test_a:block/self"));
        models.0.insert("rmc_test_a:block/ok".into(), parented("block/cube_all"));
        models.0.insert("block/cube_all".into(), parented("block/cube"));
        let log = world::log::Capture::start();
        let dropped = drop_cycles(&mut models);
        assert_eq!(dropped, ["rmc_test_a:block/a", "rmc_test_a:block/b", "rmc_test_a:block/c", "rmc_test_a:block/self"]);
        for n in &dropped {
            assert_eq!(models.texture(n, "missingno").map(|t| t.0).as_deref(), Some(model::MISSING), "{n} 应换成缺失模型");
            assert!(log.lines().iter().any(|l| l.contains(n.as_str())), "应有一条含 {n} 的警告：{:#?}", log.lines());
        }
        assert_eq!(models.texture("rmc_test_a:block/ok", "all").map(|t| t.0).as_deref(), Some("rmc_test_a:block/x"));
        assert!(drop_cycles(&mut models).is_empty(), "换过之后不再成环");
    }

    /// 物品模型类型认得的才收，不认得的（任何一层）整个定义不收（统一审查第 2 轮 A15）。
    #[test]
    fn item_model_types() {
        let m = |t: &str| serde_json::json!({ "type": t, "model": "rmc_test_a:item/x" });
        assert!(known_item_model(&m("minecraft:model")) && known_item_model(&m("model")));
        assert!(!known_item_model(&m("rmc_test_a:fancy")) && !known_item_model(&serde_json::json!({ "type": "model" })));
        let select = |inner: serde_json::Value| serde_json::json!({ "type": "select", "property": "display_context", "cases": [{ "when": "gui", "model": inner }], "fallback": m("model") });
        assert!(known_item_model(&select(m("model"))));
        assert!(!known_item_model(&select(m("nope"))));
        assert!(!known_item_model(&serde_json::json!({ "type": "condition", "on_true": m("model"), "on_false": m("nope") })));
        assert!(known_item_model(&serde_json::json!({ "type": "composite", "models": [m("model"), { "type": "empty" }] })));
    }

    /// 模组模型引用不到的贴图键、找不到的原版贴图列出来，同一个只列一次；模组命名空间找不到的贴图（读的时候写过）和原版
    /// 命名空间的模型不列（统一审查第 1 轮 A5）。
    #[test]
    fn missing_texture_refs_in_mod_models() {
        let face = |t: &str| serde_json::json!({ "texture": t });
        let elements = serde_json::json!([{ "from": [0, 0, 0], "to": [16, 16, 16], "faces": {
            "north": face("#all"), "south": face("#side"), "east": face("#side"), "west": face("#gone"), "up": face("#mod"), "down": face("#all")
        } }]);
        let tex = serde_json::json!({ "all": "block/no_such_texture", "mod": "rmc_test_a:block/gone" });
        let mut models = Models::default();
        let m = model::parse(&serde_json::json!({ "textures": tex, "elements": elements }));
        models.0.insert("rmc_test_a:block/m".into(), m);
        models.0.insert("block/v".into(), model::parse(&serde_json::json!({ "textures": tex, "elements": elements })));
        assert_eq!(models.missing_refs("rmc_test_a:block/m", &HashMap::new()), ["#gone", "#side", "minecraft:block/no_such_texture"]);
        assert!(models.missing_refs("block/v", &HashMap::new()).is_empty(), "原版命名空间的模型不列");
        let log = world::log::Capture::start();
        let names = ["rmc_test_a:block/m".to_string(), "rmc_test_a:block/m".to_string(), "block/v".to_string()];
        warn_missing_refs(&models, &HashMap::new(), names.iter());
        let hits: Vec<_> = log.lines().into_iter().filter(|l| l.contains("rmc_test_a:block/m")).collect();
        assert_eq!(hits.len(), 1, "一个模型只写一条：{:#?}", log.lines());
        assert!(hits[0].contains("#side") && hits[0].contains("minecraft:block/no_such_texture"), "{hits:?}");
        assert!(!log.lines().iter().any(|l| l.contains("block/v ")), "原版命名空间的模型不写：{:#?}", log.lines());
    }

    /// 切出图外的贴图（动画帧高大于图高、宽高是 0）当坏贴图。
    #[test]
    fn textures_that_do_not_fit() {
        let img = |w: u32, h: u32| Rgba { width: w, height: h, pixels: vec![0; (w * h * 4) as usize] };
        assert!(texture_fits(&img(16, 16), &Value::Null).is_ok());
        assert!(texture_fits(&img(16, 32), &serde_json::json!({"animation": {}})).is_ok());
        assert!(texture_fits(&img(16, 8), &serde_json::json!({"animation": {"height": 16}})).is_err());
        assert!(texture_fits(&img(16, 16), &serde_json::json!({"animation": {"height": 0}})).is_err());
        assert!(texture_fits(&img(0, 0), &Value::Null).is_err());
    }

    /// `.mcmeta` 的 `texture` 段照 26.3 `TextureMetadataSection.CODEC` 校验；段写了 `null` 不行，字段是 `null` 当没写（统一审查
    /// 第 3 轮 A21）。
    #[test]
    fn texture_section_like_26_3() {
        let img = Rgba { width: 16, height: 16, pixels: vec![0; 16 * 16 * 4] };
        let t = |v: serde_json::Value| serde_json::json!({ "texture": v });
        for ok in [
            t(serde_json::json!({})),
            t(serde_json::json!({ "blur": true, "clamp": false, "mipmap_strategy": "strict_cutout", "alpha_cutoff_bias": 0.25 })),
            t(serde_json::json!({ "blur": null, "mipmap_strategy": null })),
        ] {
            assert_eq!(texture_fits(&img, &ok), Ok(None), "{ok}");
        }
        for bad in [
            t(serde_json::json!({ "mipmap_strategy": "bogus" })),
            t(serde_json::json!({ "mipmap_strategy": 1 })),
            t(serde_json::json!({ "blur": 1 })),
            t(serde_json::json!({ "clamp": "true" })),
            t(serde_json::json!({ "alpha_cutoff_bias": "x" })),
            t(serde_json::json!(null)),
            t(serde_json::json!([])),
            serde_json::json!({ "animation": null }),
        ] {
            assert!(texture_fits(&img, &bad).is_err(), "{bad}");
        }
    }

    /// 帧时长不是正整数（0、2^32 截成 0、负数）的、帧号是负数的、图不是帧大小整数倍的模组贴图当坏贴图，不然
    /// `Animation::at` 会除以 0（统一审查第 2 轮 A9、A12，照 26.3 `AnimationMetadataSection` / `SpriteResourceLoader`）。
    #[test]
    fn animation_metadata_like_26_3() {
        let img = |w: u32, h: u32| Rgba { width: w, height: h, pixels: (0..w * h * 4).map(|i| (i / 4) as u8).collect() };
        let j = |v: serde_json::Value| serde_json::json!({ "animation": v });
        for bad in [
            j(serde_json::json!({ "frametime": 0 })),
            j(serde_json::json!({ "frametime": 4294967296u64 })),
            j(serde_json::json!({ "frametime": -2 })),
            j(serde_json::json!({ "frames": [{ "index": 0, "time": 0 }, 1] })),
            j(serde_json::json!({ "frames": [-1] })),
            j(serde_json::json!({ "frames": [{ "time": 2 }] })),
            j(serde_json::json!({ "frames": 3 })),
            j(serde_json::json!({ "interpolate": 1 })),
            j(serde_json::json!(5)),
        ] {
            assert!(texture_fits(&img(16, 32), &bad).is_err(), "{bad}");
        }
        assert!(texture_fits(&img(16, 24), &j(serde_json::json!({}))).is_err(), "24 不是 16 的整数倍");
        assert!(texture_fits(&img(16, 24), &j(serde_json::json!({ "height": 16 }))).is_err());
        assert_eq!(texture_fits(&img(16, 32), &j(serde_json::json!({ "frametime": 2.7, "frames": [1, { "index": 0, "time": 3 }] }))), Ok(Some((16, 16))));
        // 宽大于高：照 26.3 按 min×min 横着切
        let wide = j(serde_json::json!({}));
        assert_eq!(texture_fits(&img(32, 16), &wide), Ok(Some((16, 16))));
        let (s, m) = stack_frames(img(32, 16), &wide, (16, 16));
        assert_eq!((s.width, s.height, m["animation"]["height"].as_u64()), (16, 32, Some(16)));
        assert_eq!(s.get(0, 16), img(32, 16).get(16, 0), "第 2 帧是原图右半边");
        let p = pack_texture("rmc_test_a:block/wide".into(), s, &m);
        assert_eq!((p.order.len(), p.small.len()), (2, 2));
        // 写了 width 没写 height：帧高是整张图高
        assert_eq!(texture_fits(&img(32, 16), &j(serde_json::json!({ "width": 16 }))), Ok(Some((16, 16))));
        assert_eq!(texture_fits(&img(16, 32), &j(serde_json::json!({ "width": 16 }))), Ok(Some((16, 32))));
    }

    /// 需要本机有原版 jar；没有就跳过。
    #[test]
    fn bake_everything() {
        let Some(p) = crate::find_jar(None) else { return };
        let r = reg();
        let jar = Jar::open(&p).unwrap();
        let t = std::time::Instant::now();
        let b = bake(&jar, &["block/destroy_stage_0".into()]).unwrap();
        let v = &b.visuals;
        println!(
            "{:.0} ms：{} 层，{} 大图，{} 动画，{} 四边形，{} 材质，{} 模型，{} 外观",
            t.elapsed().as_secs_f32() * 1000.0,
            b.layers.len(),
            b.big.len(),
            b.animations.len(),
            v.quads.len(),
            v.materials.len(),
            v.models.len(),
            v.looks.len()
        );
        for (n, flag) in [("dirt", mflag::RAND_ROT), ("grass_block", mflag::RAND_ROT), ("sand", mflag::RAND_ROT), ("stone", mflag::RAND_MIRROR), ("bedrock", mflag::RAND_MIRROR)] {
            let Look::Cube(c) = v.look(r.default_of(n).unwrap()) else { panic!("{n} 不是整格") };
            assert!(c.list.len() == 1 && v.materials[c.list[0].1[2] as usize].flags & flag != 0, "{n}");
        }
        let empty: Vec<&str> = r.blocks.iter().filter(|b| matches!(v.look(b.base), Look::None)).map(|b| b.name).collect();
        println!("没有外观：{empty:?}");
        // 代码画的物品：静态模型故意留空。传送带由 client/src/conveyor.rs 的 item_quads 按盖板现拼（照 ModelConveyor），
        // 导出脚本不给物品模型（docs/交接单/科技模组交接.md 第 10 步）。名字和 sim::tech::conveyor::conv_named 一致。
        const CODE_DRAWN: [&str; 6] = ["conveyor_basic", "conveyor_redstone", "conveyor_dropper", "conveyor_extract", "conveyor_splitter", "conveyor_vertical"];
        let bad: Vec<&str> = r.items.iter().zip(&v.items).filter(|(_, l)| l.quads.is_empty()).map(|(i, _)| i.name).filter(|n| !CODE_DRAWN.contains(n)).collect();
        println!("没有模型的物品（代码画的除外）：{bad:?}");
        assert!(bad.is_empty());
        // 例外名单不能过时：每个都得是现有的物品，而且确实没有静态模型
        for n in CODE_DRAWN {
            let i = r.items.iter().position(|i| i.name == n).unwrap_or_else(|| panic!("例外名单里的 {n} 不是物品"));
            assert!(v.items[i].quads.is_empty(), "{n} 有静态模型了，从例外名单里删掉");
        }
        let names = visual::alt_models();
        let hollow: Vec<&String> = names.iter().zip(&v.alts).filter(|(_, a)| a.quads.is_empty()).map(|(n, _)| n).collect();
        assert!(v.alts.len() == names.len() && hollow.is_empty(), "没有面的备用模型：{hollow:?}");
    }
}
