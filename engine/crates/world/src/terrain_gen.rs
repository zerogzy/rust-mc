//! 地形。两种：
//! - 超平坦：y 0 基岩，1..=59 石头，60..=62 泥土，63 草方块（人站在 y = 64 上）。
//! - 真实地球：高度、地表、河湖海来自 `earth`；往下 3 层泥土（或沙子底下的砂岩……），再往下全是石头，y 0 基岩。
//!
//! 地底整块都是石头的区段全世界共用一份，既省内存，网格化和光照也能一眼跳过。
//! 矿（ore.rs）只放进露得出来的区段；共用的那些等挖到附近再放（`Terrain::unearth`）。

use crate::trees::{STAGES, hash, shape};
use crate::*;
use earth::{Cell, Earth, Surface};
use glam::IVec3;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

/// 超平坦最上面那层方块的 y。
pub const SURFACE: i32 = 63;
/// 表层方块下面垫几层。
const FILL: i32 = 3;

/// 全是石头的区段；最底下那个（第 0 层是基岩）。
static STONES: LazyLock<SectionBlocks> = LazyLock::new(|| Arc::new(crate::section::Section::filled(STONE)));
static BOTTOM: LazyLock<SectionBlocks> = LazyLock::new(|| Arc::new(crate::section::Section::from_fn(|i| if i < 256 { BEDROCK } else { STONE })));

/// 这个区段是不是共用的那份实心地底。
#[inline]
pub fn buried(s: &Option<SectionBlocks>) -> bool {
    s.as_ref().is_some_and(|s| Arc::ptr_eq(s, &STONES) || Arc::ptr_eq(s, &BOTTOM))
}

/// 一格地面：最高的实心方块 y、它是什么、下面垫什么、上面的水面（没有 = −1）。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ground {
    pub top: i32,
    pub id: BlockId,
    pub fill: BlockId,
    pub water: i32,
    /// 卫星地表图的类别（earth::Cell::cover）。
    pub cover: u8,
    pub sea: bool,
}

impl Ground {
    /// 某个高度原本是什么方块（近处和远景都用它，两边必须一致）。
    #[inline]
    pub fn block_at(&self, y: i32) -> BlockId {
        if y <= 0 {
            BEDROCK
        } else if y > self.top {
            if y <= self.water { self::ids().water } else { AIR }
        } else if y == self.top {
            self.id
        } else if y >= self.top - FILL {
            self.fill
        } else {
            STONE
        }
    }
}

const FLAT: Ground = Ground { top: SURFACE, id: GRASS, fill: DIRT, water: -1, cover: 0, sea: false };

struct Ids {
    water: BlockId,
    gravel: BlockId,
    sandstone: BlockId,
    snow: BlockId,
    clay: BlockId,
    mud: BlockId,
    nest: BlockId,
    grapevine: BlockId,
}

pub fn water() -> BlockId {
    ids().water
}

fn ids() -> &'static Ids {
    static I: LazyLock<Ids> = LazyLock::new(|| {
        let f = |n: &str| reg().default_of(n).unwrap_or(STONE);
        Ids { water: f("water"), gravel: f("gravel"), sandstone: f("sandstone"), snow: f("snow_block"), clay: f("clay"), mud: f("mud"), nest: reg().with(f("bee_nest"), "facing", "south"), grapevine: reg().default_of("wild_grapevine_plant").unwrap_or(AIR) }
    });
    &I
}

fn ground(c: &Cell) -> Ground {
    let i = ids();
    let (id, fill) = match c.surface {
        Surface::Grass => (GRASS, DIRT),
        Surface::Sand => (SAND, i.sandstone),
        Surface::Gravel => (i.gravel, STONE),
        Surface::Stone => (STONE, STONE),
        Surface::Snow => (i.snow, i.snow),
        Surface::Dirt => (DIRT, DIRT),
        Surface::Clay => (i.clay, i.clay),
        Surface::Mud => (i.mud, DIRT),
    };
    Ground { top: c.top, id, fill, water: c.water, cover: c.cover, sea: c.sea }
}

pub enum Terrain {
    Flat,
    Earth(Box<Planet>),
}

/// 真实地球 + 上面长的东西。
pub struct Planet {
    pub earth: Earth,
    /// 这些列不长自然的树和花草（加入植被以前的老存档里玩家动过的地方）。
    bare: HashSet<(i32, i32)>,
    plots: Mutex<Plots>,
}

/// 一列的地面和树根；旁边的列长树冠时也要用，所以留着。
struct Plot {
    ground: [Ground; 256],
    trees: Vec<flora::Tree>,
    zone: flora::Zone,
}

#[derive(Default)]
struct Plots {
    map: HashMap<(i32, i32), (u64, Arc<Plot>)>,
    tick: u64,
}

/// 留多少列；满了扔掉较早的一半。
const PLOTS: usize = 6000;

impl Planet {
    fn plot(&self, cx: i32, cz: i32) -> Option<Arc<Plot>> {
        {
            let mut p = self.plots.lock().unwrap();
            p.tick += 1;
            let now = p.tick;
            if let Some(e) = p.map.get_mut(&(cx, cz)) {
                e.0 = now;
                return Some(e.1.clone());
            }
        }
        let cells = self.earth.cells(cx * 16, cz * 16, 1, 16)?;
        let ground: [Ground; 256] = std::array::from_fn(|i| ground(&cells[i]));
        let code = self.earth.climate_or_sea(cx as f64 * 16.0 + 8.0, cz as f64 * 16.0 + 8.0);
        let mut trees = Vec::new();
        if !self.near_bare(cx, cz) && ground.iter().any(|g| g.cover != 0) {
            let g0 = |v: i32| v.div_euclid(flora::GRID);
            for gz in g0(cz * 16)..=g0(cz * 16 + 15) {
                for gx in g0(cx * 16)..=g0(cx * 16 + 15) {
                    let (x, z) = flora::place(gx, gz);
                    if (x >> 4, z >> 4) == (cx, cz) {
                        trees.extend(flora::tree(gx, gz, &ground[((z & 15) << 4 | x & 15) as usize], code));
                    }
                }
            }
        }
        let plot = Arc::new(Plot { ground, trees, zone: flora::zone(code) });
        let mut p = self.plots.lock().unwrap();
        p.tick += 1;
        let now = p.tick;
        if p.map.len() >= PLOTS {
            let mut t: Vec<u64> = p.map.values().map(|e| e.0).collect();
            let mid = t.len() / 2;
            let cut = *t.select_nth_unstable(mid).1;
            p.map.retain(|_, e| e.0 >= cut);
        }
        p.map.insert((cx, cz), (now, plot.clone()));
        Some(plot)
    }

    fn near_bare(&self, cx: i32, cz: i32) -> bool {
        !self.bare.is_empty() && (-1..=1).any(|dz| (-1..=1).any(|dx| self.bare.contains(&(cx + dx, cz + dz))))
    }

    /// 矿脉的种子：一个地方一套。
    fn lode(&self) -> u64 {
        self.earth.p.lat.to_bits().rotate_left(17) ^ self.earth.p.lon.to_bits()
    }

    fn column(&self, cx: i32, cz: i32, open: u128) -> Option<Column> {
        let own = self.plot(cx, cz)?;
        let mut around: [Option<Arc<Plot>>; 9] = Default::default();
        for (i, p) in around.iter_mut().enumerate() {
            *p = Some(if i == 4 { own.clone() } else { self.plot(cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1)? });
        }
        // 旁边的地面低下去的话，这一列的侧面会露出来
        let edge = [(1usize, 240usize, 1usize), (7, 0, 1), (3, 15, 16), (5, 0, 16)].into_iter().flat_map(|(i, from, step)| {
            let p = around[i].as_ref().unwrap();
            (0..16).map(move |k| p.ground[from + k * step].top)
        });
        let mut col = build(&own.ground, edge.min().unwrap());
        col.tops = Some(std::array::from_fn(|i| around[i].as_ref().unwrap().ground.iter().map(|g| g.top).min().unwrap() as i16));
        let bare = col.sections.iter().enumerate().fold(0, |m, (i, s)| m | ((s.is_some() && !buried(s)) as u128) << i);
        self.ore(&mut col, cx, cz, bare | open);
        if !self.bare.contains(&(cx, cz)) {
            grow_plants(&mut col, &own, cx, cz);
        }
        // 各列看到的树都按同一个顺序放，交叠的地方才会一致
        let mut trees: Vec<flora::Tree> = around.iter().flatten().flat_map(|p| p.trees.iter().copied()).filter(|t| {
            let r = flora::REACH;
            (cx * 16 - r..cx * 16 + 16 + r).contains(&t.x) && (cz * 16 - r..cz * 16 + 16 + r).contains(&t.z)
        }).collect();
        trees.sort_by_key(|t| (t.z, t.x));
        for t in &trees {
            stamp(&mut col, t, cx, cz);
            if let Some(p) = t.nest()
                && (p.x >> 4, p.z >> 4) == (cx, cz)
            {
                let (x, z) = ((p.x & 15) as usize, (p.z & 15) as usize);
                // 树叶里也能塞
                if col.get(x, p.y, z) == AIR || reg().tag(col.get(x, p.y, z), "leaves") {
                    col.set(x, p.y, z, ids().nest);
                }
            }
        }
        // 野葡萄藤：一串是竖的，整串都在同一列里
        for t in &trees {
            for p in t.grapevines() {
                if (p.x >> 4, p.z >> 4) == (cx, cz) && (0..WORLD_HEIGHT).contains(&p.y) && ids().grapevine != AIR {
                    let (x, z) = ((p.x & 15) as usize, (p.z & 15) as usize);
                    if col.get(x, p.y, z) == AIR {
                        col.set(x, p.y, z, ids().grapevine);
                    }
                }
            }
        }
        if !self.bare.contains(&(cx, cz)) {
            pepper_tree(&mut col, &own, cx, cz);
        }
        Some(col)
    }

    fn ore(&self, col: &mut Column, cx: i32, cz: i32, which: u128) {
        if let Some(t) = col.tops {
            crate::ore::fill(col, cx, cz, self.lode(), &t, which);
        }
    }

    /// 远景用：某一点的柯本气候。
    pub fn code(&self, x: i32, z: i32) -> &'static str {
        self.earth.climate_or_sea((x >> 4) as f64 * 16.0 + 8.0, (z >> 4) as f64 * 16.0 + 8.0)
    }

    /// 这一列里天然的蜂巢（树可能在北边那一列）。
    fn nests(&self, cx: i32, cz: i32) -> Vec<IVec3> {
        let near = [cz, cz - 1].into_iter().filter_map(|z| self.plot(cx, z));
        near.flat_map(|p| p.trees.iter().filter_map(|t| t.nest()).collect::<Vec<_>>()).filter(|p| (p.x >> 4, p.z >> 4) == (cx, cz)).collect()
    }

    pub fn cleared(&self, x: i32, z: i32) -> bool {
        self.near_bare(x >> 4, z >> 4)
    }
}

fn grow_plants(col: &mut Column, p: &Plot, cx: i32, cz: i32) {
    for (i, g) in p.ground.iter().enumerate() {
        let (x, z) = (i & 15, i >> 4);
        let wet = |x: i32, z: i32| (0..16).contains(&x) && (0..16).contains(&z) && {
            let n = &p.ground[(z << 4 | x) as usize];
            n.water > n.top && n.water >= g.top
        };
        let (ix, iz) = (x as i32, z as i32);
        let shore = g.water <= g.top && (wet(ix + 1, iz) || wet(ix - 1, iz) || wet(ix, iz + 1) || wet(ix, iz - 1));
        flora::plants(cx * 16 + ix, cz * 16 + iz, g, p.zone, shore, |k, id| col.set(x, g.top + k, z, id));
    }
}

/// 把一棵树落在这一列里的部分放进去。树枝能穿过树叶和花草，树叶只占空气。
fn stamp(col: &mut Column, t: &flora::Tree, cx: i32, cz: i32) {
    let s = shape(t.kind, t.stage, t.variant);
    let o = IVec3::new(t.x - cx * 16, t.y, t.z - cz * 16);
    let r = reg();
    for (i, &(p, id)) in s.cells.iter().enumerate() {
        let q = o + p;
        if (q.x | q.z) & !15 != 0 {
            continue;
        }
        let (x, z) = (q.x as usize, q.z as usize);
        let old = col.get(x, q.y, z);
        if i >= s.branches {
            if old == AIR {
                col.set(x, q.y, z, id);
            }
            continue;
        }
        if old == AIR {
            col.set(x, q.y, z, id);
            continue;
        }
        let st = r.state(old);
        if st.water() {
            let mut b = branch::of(id).unwrap();
            b.wet = true;
            col.set(x, q.y, z, b.id());
        } else if branch::of(old).is_none() && !st.flag(blocks::flag::SOLID_RENDER) {
            // 两格高的草被顶掉一半，另一半也没了
            match r.get(old, "half") {
                Some("lower") => col.set(x, q.y + 1, z, AIR),
                Some("upper") => col.set(x, q.y - 1, z, AIR),
                _ => {}
            }
            col.set(x, q.y, z, id);
        }
    }
    // 树根压着的草皮变成泥土
    if (o.x | o.z) & !15 == 0 && t.stage == STAGES && col.get(o.x as usize, o.y - 1, o.z as usize) == GRASS {
        col.set(o.x as usize, o.y - 1, o.z as usize, DIRT);
    }
}

/// 沉浸工程挑矿脉矿种用的生物群系标签（按位）。这里没有生物群系，按卫星地表、海拔和柯本气候近似：
/// 海洋 = 海水；河 = 陆上的水；沼泽 = 湿地/红树林；海滩 = 海边沙地；山 = 海拔 1500 米以上；
/// 恶地 = 冷热沙漠（BW）；针叶林 = 亚寒带（D?c/D?d）；黏土盘（沙漠/平原/恶地/热带草原/雪原）= 草地、农田、裸地或 BW；暖海 = 热带的海。
pub mod biome {
    pub const OCEAN: u16 = 1;
    pub const RIVER: u16 = 2;
    pub const SWAMP: u16 = 4;
    pub const BEACH: u16 = 8;
    pub const MOUNTAIN: u16 = 16;
    pub const BADLANDS: u16 = 32;
    pub const TAIGA: u16 = 64;
    pub const CLAY_PAN: u16 = 128;
    pub const WARM_OCEAN: u16 = 256;
}

impl Terrain {
    /// 这一列的生物群系标签（`biome`）；None = 数据还在下载。
    pub fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        use biome::*;
        let Terrain::Earth(e) = self else { return Some(CLAY_PAN) };
        let g = ground(e.earth.cells(x, z, 1, 1)?.first()?);
        let code = e.earth.climate_or_sea(x as f64, z as f64);
        let wet = g.water > g.top;
        let mut t = 0;
        if wet && g.sea {
            t |= OCEAN | if code.starts_with('A') { WARM_OCEAN } else { 0 };
        }
        if wet && !g.sea {
            t |= RIVER;
        }
        if matches!(g.cover, 90 | 95) {
            t |= SWAMP;
        }
        if !wet && g.id == SAND && g.top <= earth::SEA as i32 + 3 {
            t |= BEACH;
        }
        if g.top as f64 >= earth::SEA as f64 + 1500.0 / e.earth.p.scale {
            t |= MOUNTAIN;
        }
        if code.starts_with("BW") {
            t |= BADLANDS | CLAY_PAN;
        }
        if code.starts_with('D') && (code.ends_with('c') || code.ends_with('d')) {
            t |= TAIGA;
        }
        if !wet && matches!(g.cover, 30 | 40 | 60) {
            t |= CLAY_PAN;
        }
        Some(t)
    }

    /// `bare` = 不长自然植被的列。
    pub fn earth(e: Earth, bare: impl IntoIterator<Item = (i32, i32)>) -> Self {
        Terrain::Earth(Box::new(Planet { earth: e, bare: bare.into_iter().collect(), plots: Default::default() }))
    }

    /// n×n 个格子，每格 step 宽，取格子中间那一点。None = 数据还在下载。
    pub fn grounds(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>> {
        match self {
            Terrain::Flat => Some(vec![FLAT; n * n]),
            Terrain::Earth(e) => Some(e.earth.cells(x0, z0, step, n)?.iter().map(ground).collect()),
        }
    }

    /// 叫人先去下这一片完整方块要用的数据（边长 n 格）。
    pub fn prefetch(&self, x0: i32, z0: i32, n: usize) {
        if let Terrain::Earth(e) = self {
            e.earth.want(x0, z0, 1, n);
        }
    }

    /// 同上，地图的远处用（earth::Earth::sketch）。
    pub fn sketch(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>> {
        match self {
            Terrain::Flat => Some(vec![FLAT; n * n]),
            Terrain::Earth(e) => Some(e.earth.sketch(x0, z0, step, n)?.iter().map(ground).collect()),
        }
    }

    /// 这一列（区块坐标）的气候。
    pub fn climate(&self, cx: i32, cz: i32) -> crate::climate::Climate {
        match self {
            Terrain::Flat => crate::climate::Climate::PLAINS,
            Terrain::Earth(e) => crate::climate::Climate::koppen(e.code(cx * 16, cz * 16), e.earth.p.scale),
        }
    }

    pub fn nests(&self, cx: i32, cz: i32) -> Vec<IVec3> {
        match self {
            Terrain::Flat => Vec::new(),
            Terrain::Earth(e) => e.nests(cx, cz),
        }
    }

    /// 这些区段（按位）里还是共用纯石头的，把矿放进去。返回实际放了哪些。
    pub fn unearth(&self, col: &mut Column, cx: i32, cz: i32, which: u128) -> u128 {
        let Terrain::Earth(e) = self else { return 0 };
        let which = col.sections.iter().enumerate().fold(0, |m, (i, s)| m | (which >> i & 1 & buried(s) as u128) << i);
        e.ore(col, cx, cz, which);
        which
    }

    /// 生成一列。open = 已经挖到附近、要把矿放出来的区段。None = 数据还在下载，过一会儿再来。
    pub fn column(&self, cx: i32, cz: i32, open: u128) -> Option<Arc<Column>> {
        // 超平坦每一列都一样，共用一份
        static TEMPLATE: LazyLock<Arc<Column>> = LazyLock::new(|| Arc::new(build(&vec![FLAT; 256], SURFACE)));
        match self {
            Terrain::Flat => Some(TEMPLATE.clone()),
            Terrain::Earth(e) => Some(Arc::new(e.column(cx, cz, open)?)),
        }
    }
}

/// edge = 四周贴着的那一圈地面最低多高。
fn build(g: &[Ground], edge: i32) -> Column {
    let mut col = Column::empty();
    let low = g.iter().map(|g| g.top).min().unwrap_or(0).min(edge) - FILL;
    let high = g.iter().map(|g| g.top.max(g.water)).max().unwrap_or(0).min(WORLD_HEIGHT - 1);
    for sy in 0..=high >> 4 {
        let y0 = sy * 16;
        col.sections[sy as usize] = Some(if y0 + 16 <= low {
            if sy == 0 { BOTTOM.clone() } else { STONES.clone() }
        } else {
            Arc::new(crate::section::Section::from_fn(|i| g[i & 255].block_at(y0 + (i >> 8) as i32)))
        });
    }
    col
}

/// 森罗烧烤的花椒树（placed_feature pepper_tree：每 16 个区块一棵，长在树林里、旱地上）。
/// 形状照 PepperTreeFeature；为了各列各算各的也一致，树干离区块边至少一格，整棵树落在本区块里。
fn pepper_tree(col: &mut Column, p: &Plot, cx: i32, cz: i32) {
    static IDS: LazyLock<Option<(BlockId, BlockId)>> = LazyLock::new(|| Some((reg().default_of("pepper_log")?, reg().default_of("pepper_leaves")?)));
    let Some((log, leaves)) = *IDS else { return };
    // biome #is_forest：这里没有生物群系，按“卫星图上是树林 + 温带气候”算
    if hash(cx, cz, 901) % 16 != 0 || !matches!(p.zone, flora::Zone::Warm | flora::Zone::Mild | flora::Zone::Cool | flora::Zone::Cold | flora::Zone::Dry) {
        return;
    }
    let h = hash(cx, cz, 902);
    let (x, z) = (1 + (h & 15) as i32 % 14, 1 + (h >> 4 & 15) as i32 % 14);
    let g = &p.ground[(z << 4 | x) as usize];
    if g.cover != 10 || g.water > g.top {
        return;
    }
    let r = reg();
    let (ux, uz) = (x as usize, z as usize);
    if !r.tag(col.get(ux, g.top, uz), "substrate_overworld") {
        return;
    }
    let mut k = 0u32;
    let mut roll = || {
        k += 1;
        hash(cx * 31 + k as i32, cz, 903)
    };
    let height = 2 + (roll() % 2) as i32;
    let o = IVec3::new(x, g.top + 1, z);
    for y in 0..height + 3 {
        let id = col.get(ux, o.y + y, uz);
        if id != AIR && !r.state(id).flag(blocks::flag::REPLACEABLE) {
            return;
        }
    }
    for y in 0..=height {
        col.set(ux, o.y + y, uz, log);
    }
    let (lo, hi) = (o.y, o.y + height);
    let dist = |q: IVec3| (lo..=hi).map(|y| (q.x - o.x).abs() + (q.y - y).abs() + (q.z - o.z).abs()).min().unwrap_or(7).clamp(1, 7);
    let leaf = |col: &mut Column, q: IVec3, roll: &mut dyn FnMut() -> u32| {
        let (qx, qz) = (q.x as usize, q.z as usize);
        if col.get(qx, q.y, qz) == AIR {
            let mut s = r.with(leaves, "distance", &dist(q).to_string());
            if roll() % 4 == 0 {
                s = r.with(s, "has_pepper", "true");
            }
            col.set(qx, q.y, qz, s);
        }
    };
    for dx in -1..=1 {
        for dz in -1..=1 {
            leaf(col, IVec3::new(x + dx, o.y + height, z + dz), &mut roll);
        }
    }
    for (dx, dz) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
        leaf(col, IVec3::new(x + dx, hi + 1, z + dz), &mut roll);
    }
    for dx in -1..=1 {
        for dz in -1..=1 {
            if (dx != 0 || dz != 0) && roll() % 100 >= 40 {
                leaf(col, IVec3::new(x + dx, o.y + height - 1, z + dz), &mut roll);
            }
        }
    }
    let bottom = o.y + height - 2;
    if bottom > o.y {
        for d in [-1, 1] {
            if roll() % 2 == 0 {
                leaf(col, IVec3::new(x + d, bottom, z), &mut roll);
                leaf(col, IVec3::new(x, bottom, z + d), &mut roll);
            }
        }
    }
}
