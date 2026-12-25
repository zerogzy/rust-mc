//! 模组的地物（openspec 变更 mod-worldgen，design.md D1～D5）。
//!
//! 26.3 的 `Feature` 自己带着配置（没有 `ConfiguredFeature` 了），`PlacedFeature` 是地物加一串放置修饰器。
//! 模组 jar 里的 json 由 [`Builder`] 读成一张冻结的只读表 [`Table`]，生成区块时用。
//!
//! 每一列各算各的（和 `ore.rs` 一样）：生成一列时把周围 3×3 列的地物各走一遍，只写落在这一列里的方块，所以结果和生成的
//! 先后、线程无关。为此地物的 `place` 只能用给它的随机数，读到的方块只有地形本身和自己这一次写过的。

use crate::biome::Biomes;
use crate::blocks::Registry;
use crate::climate::Band;
use crate::generated::Generated;
use crate::terrain_gen::Ground;
use crate::height::{cell, uncell};
use crate::{AIR, BlockId, Column, LevelHeight};
use glam::IVec3;
use levelgen::BiomeKey;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

pub mod bands;
mod json;
mod ore;

pub use json::{Builder, JsonFile};

/// 地物（26.3 `Feature`）：配置在它自己里面。
pub trait Feature: Send + Sync {
    /// 在 `origin` 放一个，放成了返回 true（`Feature.place`）。只能用 `random` 取随机数，不能用全局状态：同一个地物会为
    /// 相邻的每一列各跑一遍，结果要一样。
    fn place(&self, level: &mut WorldGenLevel, random: &mut RandomSource, origin: IVec3) -> bool;
}

/// 地物类型的解析函数（26.3 `Feature.codec()`）：整个 json 对象（含 `type`）→ 地物。出错时说明原因，引擎会写进警告。
pub type FeatureCodec = fn(&Value, &FeatureLookup) -> Result<Box<dyn Feature>, String>;

/// 解析地物时能查的东西。
pub struct FeatureLookup<'a> {
    pub(crate) registry: &'a Registry,
}

/// 地物用的随机数（26.3 `RandomSource`；算法是引擎自己的 splitmix64，不和原版逐位一样）。
#[derive(Clone)]
pub struct RandomSource(u64);

fn mix(z: u64) -> u64 {
    let z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ z >> 31
}

impl RandomSource {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    /// 几个数合成一个种子。
    fn of(parts: &[u64]) -> Self {
        Self(parts.iter().fold(0x9E37_79B9_7F4A_7C15, |h, &p| mix(h ^ p).wrapping_add(0x9E37_79B9_7F4A_7C15)))
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.0)
    }
    /// 0..bound（bound ≤ 1 时是 0）。
    pub fn next_int(&mut self, bound: i32) -> i32 {
        ((self.next() >> 32).wrapping_mul(bound.max(1) as u64) >> 32) as i32
    }
    /// 两头都包括（`Mth.nextInt`：min ≥ max 时是 min）。
    fn between(&mut self, min: i32, max: i32) -> i32 {
        if min >= max { min } else { self.next_int(max - min + 1) + min }
    }
    /// [0, 1)。
    pub fn next_float(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// [0, 1)。
    pub fn next_double(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn next_bool(&mut self) -> bool {
        self.next() >> 63 != 0
    }
}

/// 一片列的地面：以 `at` 为中心、边长 2r+1 列。
pub(crate) struct Grounds<'a> {
    /// 世界从哪一层到哪一层。
    pub height: LevelHeight,
    pub at: (i32, i32),
    pub r: i32,
    pub cols: Vec<&'a [Ground; 256]>,
    /// 逐方块的地形：第几列（同 `cols`）、世界坐标 → 方块。None = 按 `cols` 的每一格地面算。
    pub blocks: Option<&'a dyn Fn(usize, IVec3) -> BlockId>,
}

impl Grounds<'_> {
    /// 第几列；不在这一片里是 None。
    fn col(&self, x: i32, z: i32) -> Option<usize> {
        let (dx, dz) = ((x >> 4) - self.at.0 + self.r, (z >> 4) - self.at.1 + self.r);
        let n = self.r * 2 + 1;
        ((0..n).contains(&dx) && (0..n).contains(&dz)).then_some((dz * n + dx) as usize)
    }

    fn at(&self, x: i32, z: i32) -> Option<&Ground> {
        Some(&self.cols[self.col(x, z)?][((z & 15) << 4 | x & 15) as usize])
    }

    /// 没有矿和植被的地形里的一格；不在这一片里是 None。
    fn block(&self, p: IVec3) -> Option<BlockId> {
        match self.blocks {
            Some(f) => Some(f(self.col(p.x, p.z)?, p)),
            None => Some(self.at(p.x, p.z)?.block_from(self.height.min_y(), p.y)),
        }
    }
}

/// 地物放置时看到的世界（26.3 `WorldGenLevel` 里用得到的几样）。
pub struct WorldGenLevel<'a> {
    ground: &'a Grounds<'a>,
    /// 原点所在的列。
    col: (i32, i32),
    /// 这次 `place` 写过的。
    over: HashMap<IVec3, BlockId>,
}

impl WorldGenLevel<'_> {
    /// 只看得到、写得到原点所在的列周围 3×3 列（`WorldGenRegion`）。
    fn near(&self, x: i32, z: i32) -> bool {
        ((x >> 4) - self.col.0).abs() <= 1 && ((z >> 4) - self.col.1).abs() <= 1
    }
    /// 这一格的方块：地形本身（没有矿和植被），或者这次 `place` 写过的。3×3 列以外的当空气。
    pub fn block(&self, p: IVec3) -> BlockId {
        if let Some(&b) = self.over.get(&p) {
            return b;
        }
        if !self.near(p.x, p.z) {
            return AIR;
        }
        self.ground.block(p).unwrap_or(AIR)
    }
    /// 写一格。只能写原点所在的列周围 3×3 列（`ensureCanWrite`），超出范围、超出世界高度不写、返回 false。
    pub fn set_block(&mut self, p: IVec3, id: BlockId) -> bool {
        let ok = self.near(p.x, p.z) && self.ground.height.contains(p.y);
        if ok {
            self.over.insert(p, id);
        }
        ok
    }
    /// 地面上面第一格空位的 y，不算水（`Heightmap.Types.OCEAN_FLOOR_WG`）。3×3 列以外的是 0。
    pub fn height(&self, x: i32, z: i32) -> i32 {
        if !self.near(x, z) {
            return 0;
        }
        self.ground.at(x, z).map_or(0, |g| g.top + 1)
    }
}

/// 原版的 y（63 到 −64）和这里的 y 怎么换（design.md D3，和 `ore.rs` 的 `veins` 一样）。
#[derive(Clone, Copy)]
struct Depth {
    top: i32,
    squeeze: f32,
    /// 不换算，原版的 y 就是这里的 y（原版地形的世界）。
    real: Option<LevelHeight>,
}

/// 原版主世界的海平面、最低、最高。
const SEA: i32 = 63;
const LOW: i32 = -64;
const HIGH: i32 = 319;
/// 原版海平面到基岩多厚。
const SPAN: i32 = SEA - LOW;

impl Depth {
    fn new(top: i32) -> Self {
        Self { top, squeeze: SPAN as f32 / (top as f32).clamp(1.0, SPAN as f32), real: None }
    }
    /// 放在哪一层；没有高度修饰器的在世界最底下。None = 太低，放不了。
    fn place(self, v: Option<i32>) -> Option<i32> {
        match (self.real, v) {
            (Some(h), None) => Some(h.min_y()),
            (Some(h), Some(v)) => (v >= h.min_y()).then_some(v),
            (None, None) => Some(0),
            (None, Some(v)) => (v >= LOW && self.y(v) >= 1).then(|| self.y(v)),
        }
    }
    fn y(self, v: i32) -> i32 {
        if v <= SEA { (self.top as f32 - (SEA - v) as f32 / self.squeeze).round() as i32 } else { self.top + (v - SEA) }
    }
    /// 反过来；比最深处还深的当最深处。
    fn v(self, y: i32) -> i32 {
        if self.real.is_some() {
            return y;
        }
        if y <= self.top { (SEA - ((self.top - y) as f32 * self.squeeze).round() as i32).max(LOW) } else { SEA + (y - self.top) }
    }
}

/// `IntProvider`。
#[derive(Clone, Debug)]
enum IntProvider {
    Constant(i32),
    Uniform(i32, i32),
    BiasedToBottom(i32, i32),
    VeryBiasedToBottom(i32, i32),
    /// (min, max, plateau)
    Trapezoid(i32, i32, i32),
    Clamped(Box<IntProvider>, i32, i32),
}

impl IntProvider {
    fn sample(&self, r: &mut RandomSource) -> i32 {
        match *self {
            Self::Constant(n) => n,
            Self::Uniform(a, b) => r.between(a, b),
            Self::BiasedToBottom(a, b) => {
                let n = r.next_int(b - a + 1);
                a + r.next_int(n + 1)
            }
            Self::VeryBiasedToBottom(a, b) => {
                let n = r.next_int(b - a + 1);
                let n = r.next_int(n + 1);
                a + r.next_int(n + 1)
            }
            Self::Trapezoid(a, b, p) => trapezoid(r, a, b, p),
            Self::Clamped(ref s, a, b) => s.sample(r).clamp(a, b),
        }
    }
}

fn trapezoid(r: &mut RandomSource, min: i32, max: i32, plateau: i32) -> i32 {
    let range = max - min;
    if plateau >= range {
        return r.between(min, max);
    }
    let start = (range - plateau) / 2;
    min + r.between(0, range - start) + r.between(0, start)
}

/// `HeightProvider`；锚点在解析时就换成了原版的 y（引擎里原版的上下限是固定的）。
#[derive(Clone, Debug)]
enum HeightProvider {
    Constant(i32),
    Uniform(i32, i32),
    Trapezoid(i32, i32, i32),
    /// (min, max, inner)
    BiasedToBottom(i32, i32, i32),
    VeryBiasedToBottom(i32, i32, i32),
}

impl HeightProvider {
    fn sample(&self, r: &mut RandomSource) -> i32 {
        match *self {
            Self::Constant(y) => y,
            Self::Uniform(a, b) => r.between(a, b),
            Self::Trapezoid(a, b, p) => trapezoid(r, a, b, p),
            Self::BiasedToBottom(a, b, inner) => {
                if b - a - inner < 0 {
                    return a;
                }
                let n = r.next_int(b - a - inner + 1);
                r.next_int(n + inner) + a
            }
            Self::VeryBiasedToBottom(a, b, inner) => {
                if b - a - inner < 0 {
                    return a;
                }
                let hi = r.between(a + inner, b);
                let hi = r.between(a, hi - 1);
                r.between(a, hi - 1 + inner)
            }
        }
    }
}

/// 放置修饰器（`PlacementModifier`）。
#[derive(Clone, Debug)]
enum Modifier {
    Count(IntProvider),
    /// 平均几次里有一次。
    Rarity(i32),
    InSquare,
    Height(HeightProvider),
    /// 引擎的气候带按列算，名单里有它才会走到这里，所以永远通过（design.md D2）。
    Biome,
}

/// 走修饰器时的位置：x、z 是世界坐标，y 是原版的（还没有高度修饰器时是 None，也就是世界最底下）。
#[derive(Clone, Copy)]
struct Spot {
    x: i32,
    z: i32,
    v: Option<i32>,
}

/// 照 `FeaturePlacer` 走一遍修饰器，深度优先。
fn walk(mods: &[Modifier], p: Spot, r: &mut RandomSource, out: &mut dyn FnMut(Spot, u64)) {
    let Some((m, rest)) = mods.split_first() else {
        let seed = r.next();
        return out(p, seed);
    };
    match m {
        Modifier::Count(n) => {
            for _ in 0..n.sample(r) {
                walk(rest, p, r, out);
            }
        }
        Modifier::Rarity(n) => {
            if r.next_float() < 1.0 / *n as f32 {
                walk(rest, p, r, out);
            }
        }
        Modifier::InSquare => {
            let (dx, dz) = (r.next_int(16), r.next_int(16));
            walk(rest, Spot { x: p.x + dx, z: p.z + dz, ..p }, r, out);
        }
        Modifier::Height(h) => {
            let v = h.sample(r);
            walk(rest, Spot { v: Some(v), ..p }, r, out);
        }
        Modifier::Biome => walk(rest, p, r, out),
    }
}

/// 地物本身：原版的矿石由引擎放，别的交给模组。
enum Body {
    Ore(ore::Ore),
    Custom(Box<dyn Feature>),
}

/// 放置地物（`PlacedFeature`）。
struct Placed {
    id: String,
    body: Arc<Body>,
    placement: Vec<Modifier>,
    /// 名字的哈希，进随机种子：多装一个模组不改变别的地物。
    key: u64,
}

/// 冻结的地物表。没有地物、也没有删掉自带矿时不建（[`Builder::finish`] 返回 None）。
pub struct Table {
    placed: Vec<Placed>,
    /// 每个气候带：(步骤, `placed` 的下标)，按步骤排好，同一步骤里按加的先后。
    bands: [Vec<(usize, usize)>; 5],
    /// 每个气候带里去掉了哪些自带的矿（按位，`ore::ROWS` 的行）。
    no_ore: [u64; 5],
    /// 上面这些矿的原版放置名。
    removed: Vec<&'static str>,
    /// 有群系的世界用的规则，按先后；到建世界时才按那里的群系展开（[`Rules::by_biome`]）。
    by_biome: Vec<BiomeRule>,
}

/// 见 [`Builder::biome_rule`]。
struct BiomeRule {
    biomes: Vec<String>,
    steps: Vec<usize>,
    placed: usize,
    adding: bool,
}

/// 一列按什么挑地物：没有群系的世界按气候带，原版世界按群系。
#[derive(Clone, Copy)]
pub(crate) enum Zone {
    Band(Band),
    Biome(BiomeKey),
}

/// 引擎里算在"草木"的步骤。真实地球里在它之前的地物压在树下面，它和之后的在树之后写。
pub const VEGETAL: u8 = 9;

impl Table {
    /// 这个气候带里的放置地物，按放的先后：(步骤的序号, 放置地物的 id)。
    pub fn features(&self, b: Band) -> Vec<(usize, &str)> {
        self.bands[b.index()].iter().map(|&(s, i)| (s, self.placed[i].id.as_str())).collect()
    }

    /// 按气候带的世界用不用得上这张表。
    fn has_bands(&self) -> bool {
        !self.removed.is_empty() || self.bands.iter().any(|l| !l.is_empty())
    }

    fn view(&self, set: Option<&Vec<String>>) -> View {
        let has = |n: &str| set.is_none_or(|s| s.iter().any(|x| x == n));
        let no_ore = self.removed.iter().filter(|n| has(&format!("!{n}"))).fold(0, |m, n| m | crate::ore::rows_of(n));
        View { on: self.placed.iter().map(|p| has(&p.id)).collect(), no_ore }
    }
}

/// 一组名单下哪些地物有效。
#[derive(Clone)]
struct View {
    on: Vec<bool>,
    no_ore: u64,
}

/// 一个世界用的地物：表，加上哪些列是以前生成的（design.md D6）。
pub(crate) struct Rules {
    table: Arc<Table>,
    past: Generated,
    /// 第 0 个是现在的全部，后面是 `past` 的每一组。
    views: Vec<View>,
    /// 每个群系里放什么，排法同 [`Table::bands`]。按气候带的世界是空的。
    biomes: HashMap<BiomeKey, Vec<(usize, usize)>>,
    /// 按群系的世界高度用真实的 y，不换算。
    real: Option<LevelHeight>,
    /// 有没有自定义地物。
    custom: bool,
}

/// 一列放地物要的东西，和这一列一起存着（`Column::mods`），挖开地底时不用再查地形。
pub struct ColumnMods {
    rules: Arc<Rules>,
    /// 周围 3×3 列的气候带和视图。
    around: [(Zone, u16); 9],
    /// 自定义地物写进还没放矿的地底区段的方块：(列内下标 x | z<<4 | y<<8, 方块)，按写的先后。
    late: Vec<(u32, BlockId)>,
}

impl Rules {
    fn build(table: Arc<Table>, past: &Generated, biomes: HashMap<BiomeKey, Vec<(usize, usize)>>, real: Option<LevelHeight>) -> Self {
        let views = std::iter::once(table.view(None)).chain(past.sets().iter().map(|s| table.view(Some(s)))).collect();
        let mut r = Self { custom: false, table, past: past.clone(), views, biomes, real };
        let custom = r.used().any(|i| matches!(*r.table.placed[i].body, Body::Custom(_)));
        r.custom = custom;
        r
    }

    /// 按气候带的世界。表里没有给气候带的东西时是 None。
    pub fn by_band(table: Arc<Table>, past: &Generated) -> Option<Self> {
        table.has_bands().then(|| Self::build(table, past, HashMap::new(), None))
    }

    /// 有群系的世界：把规则按 `data` 里的群系和标签展开。一个群系都没对上时是 None。
    pub fn by_biome(table: Arc<Table>, past: &Generated, data: &Biomes, height: LevelHeight) -> Option<Self> {
        let mut biomes: HashMap<BiomeKey, Vec<(usize, usize)>> = HashMap::new();
        for key in data.keys() {
            let mut list = Vec::new();
            for r in table.by_biome.iter().filter(|r| r.biomes.iter().any(|b| data.is(key, b))) {
                if !r.adding {
                    list.retain(|&(s, p)| p != r.placed || !r.steps.contains(&s));
                    continue;
                }
                for &s in &r.steps {
                    if !list.contains(&(s, r.placed)) {
                        list.push((s, r.placed));
                    }
                }
            }
            list.sort_by_key(|e| e.0); // 稳定排序：同一步骤里还是加的先后
            if !list.is_empty() {
                biomes.insert(key, list);
            }
        }
        (!biomes.is_empty()).then(|| Self::build(table, past, biomes, Some(height)))
    }

    /// 用到的放置地物（下标，有重复）。
    fn used(&self) -> impl Iterator<Item = usize> {
        let bands = self.table.bands.iter().filter(|_| self.real.is_none());
        bands.chain(self.biomes.values()).flatten().map(|e| e.1)
    }

    /// 地物名单（记进 [`Generated`]）：用到的放置地物，加上去掉的自带矿 `!<原版放置名>`。
    pub fn set(&self) -> Vec<String> {
        let mut v: Vec<String> = self.used().map(|i| self.table.placed[i].id.clone()).collect();
        if self.real.is_none() {
            v.extend(self.table.removed.iter().map(|n| format!("!{n}")));
        }
        v.sort();
        v.dedup();
        v
    }

    /// 自定义地物读地形要多看几圈（design.md D5）；只有矿时看一圈就够。
    pub fn reach(&self) -> i32 {
        if self.custom { 2 } else { 1 }
    }

    /// 地面最低处在 `top` 的一列，原版的 y 怎么换。
    fn depth(&self, top: i32) -> Depth {
        Depth { real: self.real, ..Depth::new(top) }
    }

    pub fn column(self: &Arc<Self>, c: (i32, i32), bands: [Zone; 9]) -> ColumnMods {
        let around = std::array::from_fn(|i| {
            let o = (c.0 + i as i32 % 3 - 1, c.1 + i as i32 / 3 - 1);
            (bands[i], self.past.index_of(o).map_or(0, |s| s + 1))
        });
        ColumnMods { rules: self.clone(), around, late: Vec::new() }
    }
}

impl ColumnMods {
    /// 每一列里去掉了哪些自带的矿（给 `ore::fill`）。
    pub fn no_ore(&self) -> [u64; 9] {
        let v = &self.rules.views;
        self.around.map(|(z, o)| match z {
            Zone::Band(b) => self.rules.table.no_ore[b.index()] & v[self.around[4].1 as usize].no_ore & v[o as usize].no_ore,
            Zone::Biome(_) => 0, // 自带的矿不放在有群系的世界里
        })
    }

    /// 第 `i` 列（3×3）里要放的地物：(步骤, 放置地物)。两边生成时都有它才放。
    fn active(&self, i: usize) -> impl Iterator<Item = (usize, &Placed)> {
        let (r, (z, o)) = (&self.rules, self.around[i]);
        let (mine, theirs) = (&r.views[self.around[4].1 as usize], &r.views[o as usize]);
        let list = match z {
            Zone::Band(b) => &r.table.bands[b.index()][..],
            Zone::Biome(k) => r.biomes.get(&k).map_or(&[][..], |l| l),
        };
        list.iter().filter(|&&(_, p)| mine.on[p] && theirs.on[p]).map(|&(s, p)| (s, &r.table.placed[p]))
    }

    /// 把模组的矿放进这些区段（按位）。`ground` = 周围一圈的地形，检查矿露没露在空气里用；None = 这些区段四周都是实心的。
    pub(crate) fn ores(&self, col: &mut Column, c: (i32, i32), seed: u64, which: u128, ground: Option<&Grounds>) {
        let Some(tops) = col.tops else { return };
        if which == 0 {
            return;
        }
        for (i, &top) in tops.iter().enumerate() {
            let o = (c.0 + i as i32 % 3 - 1, c.1 + i as i32 / 3 - 1);
            for (step, p) in self.active(i) {
                if let Body::Ore(ore) = p.body.as_ref() {
                    ore::scatter(ore, &p.placement, &[seed, o.0 as u64, o.1 as u64, step as u64, p.key], self.rules.depth(top as i32), o, &mut ore::Target { col, c, which, ground });
                }
            }
        }
    }

    /// 跑一遍自定义地物，返回落在这一列里的方块：(步骤, 列内下标, 方块)，按写的先后。
    pub(crate) fn customs(&self, tops: &[i16; 9], c: (i32, i32), seed: u64, ground: &Grounds) -> Vec<(u8, u32, BlockId)> {
        let mut out = Vec::new();
        if !self.rules.custom {
            return out;
        }
        for (i, &top) in tops.iter().enumerate() {
            let o = (c.0 + i as i32 % 3 - 1, c.1 + i as i32 / 3 - 1);
            let depth = self.rules.depth(top as i32);
            for (step, p) in self.active(i) {
                let Body::Custom(f) = p.body.as_ref() else { continue };
                let mut r = RandomSource::of(&[seed, o.0 as u64, o.1 as u64, step as u64, p.key]);
                walk(&p.placement, Spot { x: o.0 * 16, z: o.1 * 16, v: None }, &mut r, &mut |s, seed| {
                    let Some(y) = depth.place(s.v) else { return };
                    let mut level = WorldGenLevel { ground, col: o, over: HashMap::new() };
                    let at = IVec3::new(s.x, y, s.z);
                    let run = std::panic::AssertUnwindSafe(|| f.place(&mut level, &mut RandomSource::new(seed), at));
                    if let Err(e) = std::panic::catch_unwind(run) {
                        crate::log::error(format!("地物 {} 在区块 ({}, {}) 放置时 panic", p.id, o.0, o.1));
                        std::panic::resume_unwind(e);
                    }
                    out.extend(level.over.iter().filter(|(q, _)| (q.x >> 4, q.z >> 4) == c).map(|(q, &id)| (step as u8, cell(q.x, q.y, q.z), id)));
                });
            }
        }
        out
    }

    /// 记下落在共用地底区段里的方块，等 [`Self::unbury`]。
    pub(crate) fn keep(&mut self, cells: Vec<(u32, BlockId)>) {
        self.late = cells;
    }

    /// 这些区段（按位）刚放完矿：把自定义地物写在里面的方块补上。
    pub(crate) fn unbury(&self, col: &mut Column, which: u128) {
        for &(k, id) in &self.late {
            let (x, y, z) = uncell(k);
            if col.height.index(y >> 4).is_some_and(|i| which >> i & 1 != 0) {
                col.set(x, y, z, id);
            }
        }
    }
}

static TABLE: std::sync::OnceLock<Arc<Table>> = std::sync::OnceLock::new();

/// 装上全局的地物表，只能一次。
pub fn install(t: Arc<Table>) -> Result<(), String> {
    TABLE.set(t).map_err(|_| "地物表已经装过一次，不能再装".to_string())
}

/// 装上的地物表；没有模组加地物时是 None。
pub fn installed() -> Option<Arc<Table>> {
    TABLE.get().cloned()
}

/// `GenerationStep.Decoration` 的名字，按先后。
pub const STEPS: [&str; 11] = [
    "raw_generation", "lakes", "local_modifications", "underground_structures", "surface_structures", "strongholds", "underground_ores",
    "underground_decoration", "fluid_springs", "vegetal_decoration", "top_layer_modification",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain_gen::{Stub, Terrain};
    use serde_json::json;

    /// 带随机数的规则（`random_block_match`、露空丢弃）也和一次放出多少区段无关：每格的随机数按坐标算，不按顺序取。
    #[test]
    fn random_rules_do_not_depend_on_order() {
        let file = |id: &str, json| JsonFile { id: id.into(), at: id.into(), json };
        let ore = json!({
            "type": "minecraft:ore", "size": 20, "discard_chance_on_air_exposure": 0.5,
            "targets": [{"target": {"predicate_type": "minecraft:random_block_match", "block": "minecraft:stone", "probability": 0.5}, "state": "minecraft:gold_block"}]
        });
        let placed = json!({"feature": "t:ore", "placement": [
            {"type": "minecraft:count", "count": 12}, {"type": "minecraft:in_square"},
            {"type": "minecraft:height_range", "height": {"type": "minecraft:uniform", "min_inclusive": {"above_bottom": 0}, "max_inclusive": {"absolute": 63}}}
        ]});
        let mut b = Builder::new(crate::reg(), &[], &[file("t:ore", ore)], &[file("t:ore", placed)]);
        for band in Band::ALL {
            b.add(band, 6, "t:ore");
        }
        let t = Terrain::stub(Stub::flat(200, crate::STONE, "Cfb"), b.finish(), &Generated::default());
        let gold = crate::reg().default_of("gold_block").unwrap();
        for c in 0..8 {
            let all = t.column(c, 3, u128::MAX).unwrap();
            let mut steps = (*t.column(c, 3, 0).unwrap()).clone();
            for sy in [5, 0, 11, 3, 1, 12, 2, 4, 10, 6, 9, 7, 8] {
                t.unearth(&mut steps, c, 3, 1 << sy);
            }
            let mut n = 0;
            for y in 0..220 {
                for i in 0..256 {
                    let (x, z) = (i & 15, i >> 4);
                    assert_eq!(steps.get(x, y, z), all.get(x, y, z), "列 {c} ({x}, {y}, {z})");
                    n += (all.get(x, y, z) == gold) as u32;
                }
            }
            assert!(n > 100, "前提：放进了矿，只有 {n} 个");
        }
    }
}
