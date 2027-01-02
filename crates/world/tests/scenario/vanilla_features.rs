//! 场景测试：原版世界里的地表地物（openspec 变更 terrain-features，specs/vanilla-features/spec.md，一个场景一个测试）。
//!
//! - 对照（[`Reference`]）是测试自己用 `levelgen` 算周围的整列地形、九张清单和它们各自排在前面的邻居的清单（[`Direct`]），
//!   照规格「边界上的树不长在邻居的树冠底下」的文字去掉该去掉的树（openspec 变更 feature-borders），
//!   再照规格「清单怎么叠」的文字叠起来，不经过 `world::vanilla`；
//!   能不能替换取 `levelgen` 的方块表，`#minecraft:replaceable_by_trees` 取官方 jar。
//! - 森林、丛林、雪原这些地方由测试用 `levelgen` 的群系自己找，找到的先核对前提；找不到就失败。
//! - 要本机的官方 26.3 jar，没有就失败。
//! - 模组地物用 `worldgen::Builder` 直接拼表，不装测试模组。
//!
//! 「存了再开」、远景、别的预设和视图不在这里。

use glam::IVec3;
use levelgen::feature::{BlockPos, BlockSet, Change, Decorator, FeatureChunk, FeatureData, Region, State};
use levelgen::{BiomeKey, Chunk, ChunkBiomes, MultiNoiseBiomeSource, WorldgenData};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, LazyLock};
use world::generated::Generated;
use world::generator::{GeneratorContext, Registry};
use world::height::cell;
use world::log::Capture;
use world::terrain_gen::Terrain;
use world::vanilla::{Write, block_for, write_all};
use world::worldgen::{Builder, Feature, FeatureLookup, JsonFile, RandomSource, STEPS, Table, WorldGenLevel};
use world::{AIR, BlockId, Column, Identifier, LevelHeight, SAND, reg};

type At = (i32, i32);

const SEED: i64 = 12345;
const MIN_Y: i32 = -64;
const MAX_Y: i32 = 319;
const ROWS: usize = (MAX_Y - MIN_Y + 1) as usize;
/// 海面那一格水的 y。
const SEA: i32 = 62;

// ---------------- 数据和生成器 ----------------

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

/// 对照的地形：直接用 `levelgen`，底层取法。
static DIRECT: LazyLock<levelgen::ChunkGenerator> = LazyLock::new(|| {
    let data = WorldgenData::open(&JAR).unwrap();
    let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
    levelgen::ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), SEED).unwrap()
});

/// 对照的装饰。
static DECORATOR: LazyLock<Decorator> = LazyLock::new(|| {
    let mut all: Vec<BiomeKey> = Vec::new();
    for (_, biome) in MultiNoiseBiomeSource::overworld().parameters() {
        if !all.contains(biome) {
            all.push(*biome);
        }
    }
    Decorator::new(Arc::new(FeatureData::open(&JAR).unwrap()), &all).unwrap()
});

static BY_TREES: LazyLock<BlockSet> =
    LazyLock::new(|| DECORATOR.data().block_tag("minecraft:replaceable_by_trees").unwrap().expect("官方 jar 里没有标签 replaceable_by_trees"));

/// 被测的：游戏按预设 `minecraft:normal` 建的地形。
static TERRAIN: LazyLock<Terrain> = LazyLock::new(new_terrain);
/// 同上，设置里写 `"features": false`。
static BARE: LazyLock<Terrain> = LazyLock::new(|| build(false, &Generated::default(), None));

fn new_terrain() -> Terrain {
    build(true, &Generated::default(), None)
}

fn build(features: bool, generated: &Generated, table: Option<Arc<Table>>) -> Terrain {
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let mut stem = p.overworld.clone();
    if !features {
        stem.settings["features"] = json!(false);
    }
    let settings = stem.settings.clone();
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &settings,
        dimension: &p.overworld.dimension,
        jar: Some(&JAR),
        bare: &[],
        generated,
        table,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    r.create(p.id, stem, &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

fn column(t: &Terrain, (cx, cz): At) -> Arc<Column> {
    t.column(cx, cz, 0).expect("原版地形不用等数据")
}

/// 八个线程一起生成这些列，结果的次序同 `list`。
fn columns(t: &Terrain, list: &[At]) -> Vec<Arc<Column>> {
    std::thread::scope(|s| {
        let work = |part: &[At]| part.iter().map(|&c| column(t, c)).collect::<Vec<_>>();
        let threads: Vec<_> = list.chunks(list.len().div_ceil(8)).map(|part| s.spawn(move || work(part))).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

/// 一列里的每一格：(x, y, z)，从下往上。
fn cells() -> impl Iterator<Item = (usize, i32, usize)> {
    (MIN_Y..=MAX_Y).flat_map(|y| (0..256usize).map(move |i| (i % 16, y, i / 16)))
}

fn assert_same(a: &Column, b: &Column, what: &str) {
    for (x, y, z) in cells() {
        let (p, q) = (a.get(x, y, z), b.get(x, y, z));
        assert!(p == q, "{what}：({x}, {y}, {z}) 一边是 {}，一边是 {}", world::name_of(p), world::name_of(q));
    }
}

// ---------------- 认方块 ----------------

fn ident(id: BlockId) -> &'static str {
    reg().block_ident(id).as_str()
}

fn is_log(id: BlockId) -> bool {
    reg().tag(id, "minecraft:logs")
}

fn is_leaves(id: BlockId) -> bool {
    reg().tag(id, "minecraft:leaves")
}

fn is_reef(id: BlockId) -> bool {
    let name = ident(id);
    name.contains("_coral") || name.ends_with("seagrass")
}

fn count(c: &Column, is: impl Fn(BlockId) -> bool) -> usize {
    cells().filter(|&(x, y, z)| is(c.get(x, y, z))).count()
}

/// 对照里的方块在引擎里应该是什么名字：同名，只有深板岩是石头、可疑的沙子是沙子。
fn engine_name(s: State) -> &'static str {
    match s.block().name() {
        "minecraft:deepslate" => "minecraft:stone",
        "minecraft:suspicious_sand" => "minecraft:sand",
        name => name,
    }
}

/// 引擎的方块和对照的名字、属性都一样。不用 `block_for`。
fn matches(s: State, id: BlockId) -> bool {
    let name = engine_name(s);
    if ident(id) != name {
        return false;
    }
    if name != s.block().name() {
        return true; // 换成了别的方块，那个方块没有属性
    }
    let text = s.name();
    let listed = text.split_once('[').map_or("", |t| t.1.trim_end_matches(']'));
    let both = |k: &str| s.get(k).is_some() && s.get(k) == reg().get(id, k);
    reg().block(id).props.iter().all(|p| both(p.name)) && listed.split_terminator(',').all(|p| both(p.split_once('=').unwrap().0))
}

// ---------------- 对照 ----------------

/// 两格高的植物的一半：`Some(true)` 是上半株。
fn upper(s: State) -> Option<bool> {
    match s.get("half") {
        Some("upper") => Some(true),
        Some("lower") => Some(false),
        _ => None,
    }
}

/// 树干：原木，巨型蘑菇的柄。
fn is_trunk(s: State) -> bool {
    s.block().name().ends_with("_log") || s.block().name() == "minecraft:mushroom_stem"
}

/// 长不了树干的地方：不是空气、不可替换、不在 `#minecraft:replaceable_by_trees` 里、也不是原木。
fn stops_trunk(s: State) -> bool {
    !s.is_air() && !s.can_be_replaced() && !BY_TREES.has(s) && !s.block().name().ends_with("_log")
}

/// `b` 是 `a` 的另一半。
fn other_half(a: State, b: State) -> bool {
    upper(a).is_some() && a.block() == b.block() && upper(b) == upper(a).map(|u| !u)
}

/// 八个线程分着算，结果的次序同 `list`。
fn spread<T: Sync, R: Send>(list: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if list.is_empty() {
        return Vec::new();
    }
    let f = &f;
    std::thread::scope(|s| {
        let threads: Vec<_> = list.chunks(list.len().div_ceil(8)).map(|part| s.spawn(move || part.iter().map(f).collect::<Vec<R>>())).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

/// 清单次序（先 z 后 x）排在一个区块前面的四个邻居：(dx, dz)。
const BEFORE: [At; 4] = [(-1, -1), (0, -1), (1, -1), (-1, 0)];

/// 藤蔓能贴的五个方向：属性名和那一格在哪边 (dx, dy, dz)。几个方向都贴着树时取排在前面的。
const SIDES: [(&str, [i32; 3]); 5] = [("up", [0, 1, 0]), ("north", [0, 0, -1]), ("south", [0, 0, 1]), ("west", [-1, 0, 0]), ("east", [1, 0, 0])];

/// 这些区块，加上各自排在前面的四个邻居（判断树去不去掉要它们的清单）。有重复的。
fn with_earlier(list: impl IntoIterator<Item = At>) -> Vec<At> {
    list.into_iter().flat_map(|(x, z)| std::iter::once((x, z)).chain(BEFORE.into_iter().map(move |(dx, dz)| (x + dx, z + dz)))).collect()
}

/// 一个区块直接用 `levelgen` 装饰出来的清单：全部改动（连落在邻居区块里的），和每棵树的树干底。
struct Listing {
    /// `Region::changes_by_step()`：一格只有一条。
    changes: Vec<Change>,
    /// `Region::plants()`：[`Change::plant`] 减一是这里的下标。
    plants: Vec<BlockPos>,
    /// 位置 [x, y, z] → `changes` 的下标。
    index: HashMap<[i32; 3], usize>,
    /// 每一列（世界 x、z）最高的挡 `OCEAN_FLOOR` 高度图的改动的 y；没有的列不在里面。
    cover: HashMap<At, i32>,
}

impl Listing {
    fn new(changes: Vec<Change>, plants: Vec<BlockPos>) -> Self {
        let data = DECORATOR.data();
        let index = changes.iter().enumerate().map(|(i, c)| ([c.pos.x, c.pos.y, c.pos.z], i)).collect();
        let mut cover: HashMap<At, i32> = HashMap::new();
        for c in changes.iter().filter(|c| data.blocks_motion(c.state)) {
            let top = cover.entry((c.pos.x, c.pos.z)).or_insert(c.pos.y);
            *top = (*top).max(c.pos.y);
        }
        Self { changes, plants, index, cover }
    }

    /// 这张清单在这一格的改动。
    fn change(&self, x: i32, y: i32, z: i32) -> Option<&Change> {
        self.index.get(&[x, y, z]).map(|&i| &self.changes[i])
    }

    /// 每条改动算哪棵树的（树的编号，0 = 不算哪棵的），次序同 `changes`。
    /// 规格「边界上的树不长在邻居的树冠底下」：树自己写的格子算它的；别的地物写的雪层，正下方那一格是树写的，跟那棵树；
    /// 藤蔓贴着的那一格是树写的，跟那棵树。只看树自己写的格子，不连环。
    fn owners(&self) -> Vec<u16> {
        let tree_at = |x: i32, y: i32, z: i32| self.change(x, y, z).map_or(0, |c| c.plant);
        let owner = |c: &Change| {
            let p = c.pos;
            if c.plant != 0 {
                return c.plant;
            }
            match c.state.block().name() {
                "minecraft:snow" => tree_at(p.x, p.y - 1, p.z),
                "minecraft:vine" => {
                    let stuck = SIDES.iter().filter(|s| c.state.get(s.0) == Some("true"));
                    stuck.map(|s| tree_at(p.x + s.1[0], p.y + s.1[1], p.z + s.1[2])).find(|&k| k != 0).unwrap_or(0)
                }
                _ => 0,
            }
        };
        self.changes.iter().map(owner).collect()
    }
}

/// 直接用 `levelgen` 算的地形和清单，按区块记着，同一个区块只算一次。
#[derive(Default)]
struct Direct {
    /// 放地物之前的整列地形。
    ground: HashMap<At, Arc<FeatureChunk>>,
    biomes: HashMap<At, Arc<ChunkBiomes>>,
    lists: HashMap<At, Arc<Listing>>,
}

impl Direct {
    /// 算出这些区块的清单（已经有的不重算），连同每张清单要的周围 3×3 的地形和群系。八个线程分着算。
    fn prepare(&mut self, want: impl IntoIterator<Item = At>) {
        let mut lists: Vec<At> = want.into_iter().filter(|c| !self.lists.contains_key(c)).collect();
        lists.sort();
        lists.dedup();
        let around = |&(x, z): &At| (0..9).map(move |k| (x + k % 3 - 1, z + k / 3 - 1));
        let mut bare: Vec<At> = lists.iter().flat_map(around).filter(|c| !self.ground.contains_key(c)).collect();
        bare.sort();
        bare.dedup();
        let data = DECORATOR.data();
        let made = spread(&bare, |&(x, z)| (Arc::new(FeatureChunk::new(data, &DIRECT.generate(x, z)).unwrap()), Arc::new(DIRECT.chunk_biomes(x, z))));
        for (c, (ground, biomes)) in bare.into_iter().zip(made) {
            self.ground.insert(c, ground);
            self.biomes.insert(c, biomes);
        }
        let made = spread(&lists, |&c| self.decorate(c));
        for (c, list) in lists.into_iter().zip(made) {
            self.lists.insert(c, Arc::new(list));
        }
    }

    /// 在没装饰过的地形上装饰区块 (ax, az) 一遍。周围 3×3 的地形和群系要已经算好。
    fn decorate(&self, (ax, az): At) -> Listing {
        let near = |k: i32| (ax + k % 3 - 1, az + k / 3 - 1);
        // 四分之一格坐标的群系；放大以后最多往外查一格，落在九个区块以外的取最近的
        let biome = |x: i32, y: i32, z: i32| {
            let (x, z) = (x.clamp(ax * 4 - 4, ax * 4 + 7), z.clamp(az * 4 - 4, az * 4 + 7));
            self.biomes[&(x >> 2, z >> 2)].get(x, y, z)
        };
        let mut region = Region::new(DECORATOR.data(), std::array::from_fn(|k| self.ground[&near(k as i32)].clone()), SEED, 63, &biome);
        DECORATOR.decorate(&mut region, ax, az, (0..9).flat_map(|k| self.biomes[&near(k)].distinct()));
        Listing::new(region.changes_by_step(), region.plants().to_vec())
    }

    /// 区块 `c` 的清单；要先 [`Direct::prepare`]。
    fn list(&self, c: At) -> &Listing {
        self.lists.get(&c).unwrap_or_else(|| panic!("区块 {c:?} 的清单还没算"))
    }

    /// 区块 `a` 的清单里每棵树该不该整棵不写，下标是树的编号减一。
    /// 规格「边界上的树不长在邻居的树冠底下」：树干底在自己区块里、离某个排在前面的邻居的共同边界不超过 8 格，
    /// 而且那个邻居的清单（不管它自己的树去没去掉）在树干底这一列、不低于树干底的地方写了挡 `OCEAN_FLOOR` 高度图的方块，
    /// 或者在这棵树落在自己区块里的树干上写了树顶不掉的方块。
    /// `a` 和它排在前面的四个邻居的清单要已经算好。
    fn dropped(&self, a: At) -> Vec<bool> {
        let list = self.list(a);
        let gone = |(k, p): (usize, &BlockPos)| {
            if (p.x >> 4, p.z >> 4) != a {
                return false;
            }
            let (x, z) = (p.x & 15, p.z & 15);
            BEFORE.iter().any(|&(dx, dz)| {
                // 邻居在西边看离西边界，在东边看离东边界，在北边看离北边界；斜的两条都要
                let close = (dx != -1 || x < 8) && (dx != 1 || x >= 8) && (dz != -1 || z < 8);
                let covered = |b: &Listing| b.cover.get(&(p.x, p.z)).is_some_and(|&top| top >= p.y);
                let stopped = |b: &Listing| {
                    let trunk = list.changes.iter().filter(|c| c.plant as usize == k + 1 && is_trunk(c.state) && (c.pos.x >> 4, c.pos.z >> 4) == a);
                    trunk.filter_map(|c| b.change(c.pos.x, c.pos.y, c.pos.z)).any(|o| stops_trunk(o.state))
                };
                let neighbor = || self.list((a.0 + dx, a.1 + dz));
                close && (covered(neighbor()) || stopped(neighbor()))
            })
        };
        list.plants.iter().enumerate().map(gone).collect()
    }
}

/// 手算的一列。下标 (y + 64) + (x + z*16)*384。
struct Reference {
    /// 放地物之前的地形。
    base: Vec<State>,
    now: Vec<State>,
    /// 上半株那一格写不进去的碰到几次：两半都不写，这里是把先写了的下半株变回空气。
    orphans: usize,
}

fn at(x: i32, y: i32, z: i32) -> usize {
    (y - MIN_Y) as usize + ((x & 15) + (z & 15) * 16) as usize * ROWS
}

impl Reference {
    fn new((cx, cz): At) -> Self {
        // 周围九个区块的清单，和它们各自排在前面的邻居的清单（相对这一列 dx −2..=2、dz −2..=1，一共 20 张）；
        // 每张清单要它周围 3×3 的地形和群系（dx −3..=3、dz −3..=2）
        let nine: Vec<At> = (0..9).map(|i| (cx + i % 3 - 1, cz + i / 3 - 1)).collect();
        let mut direct = Direct::default();
        direct.prepare(with_earlier(nine.iter().copied()));

        // 九张清单里落在这一列的：(步骤, 清单的 z、x, 列内的 x、z、y, 方块)；该整棵不写的树连同跟着它的雪层、藤蔓不在里面
        let mut writes: Vec<(u8, i32, i32, i32, i32, i32, State)> = Vec::new();
        for &(ax, az) in &nine {
            let list = direct.list((ax, az));
            let gone = direct.dropped((ax, az));
            for (c, tree) in list.changes.iter().zip(list.owners()) {
                if tree != 0 && gone[tree as usize - 1] {
                    continue;
                }
                if (c.pos.x >> 4, c.pos.z >> 4) == (cx, cz) {
                    writes.push((c.step, az, ax, c.pos.x & 15, c.pos.z & 15, c.pos.y, c.state));
                }
            }
        }
        // 先按步骤，再按清单的 z、x；同一张清单里从下往上，下半株先写
        writes.sort_by_key(|&(step, az, ax, x, z, y, _)| (step, az, ax, x, z, y));

        let ground = &direct.ground[&(cx, cz)];
        let mut base = vec![State::AIR; 256 * ROWS];
        for (x, y, z) in cells() {
            base[at(x as i32, y, z as i32)] = ground.get(x as i32, y, z as i32);
        }
        let mut r = Self { now: base.clone(), base, orphans: 0 };
        let mut written = vec![false; 256 * ROWS];
        for (_, _, _, x, z, y, new) in writes {
            r.put(&mut written, (x, y, z), new);
        }
        r
    }

    fn get(&self, x: i32, y: i32, z: i32) -> State {
        if (MIN_Y..=MAX_Y).contains(&y) { self.now[at(x, y, z)] } else { State::AIR }
    }

    /// 规格「清单怎么叠」：在一格写 Y（`new`）。
    fn put(&mut self, written: &mut [bool], (x, y, z): (i32, i32, i32), new: State) {
        let i = at(x, y, z);
        let old = self.now[i];
        let below = self.get(x, y - 1, z);
        // 要写上半株而底下不是同一种的下半株时不写
        if upper(new) == Some(true) && !other_half(new, below) {
            return;
        }
        let allowed = !written[i] || old.is_air() || (!new.can_be_replaced() && (old.can_be_replaced() || BY_TREES.has(old)));
        if !allowed {
            if upper(new) == Some(true) && !other_half(below, old) {
                self.now[i - 1] = State::AIR;
                self.orphans += 1;
            }
            return;
        }
        // 顶掉了某株的一半，另一半变成空气，长在水里的变成水
        if let Some(up) = upper(old) {
            let y = if up { y - 1 } else { y + 1 };
            if other_half(old, self.get(x, y, z)) {
                let wet = old.get("waterlogged") == Some("true") || old.block().name() == "minecraft:tall_seagrass";
                self.now[at(x, y, z)] = if wet { State::by_name("minecraft:water").unwrap() } else { State::AIR };
                written[at(x, y, z)] = true;
            }
        }
        self.now[i] = new;
        written[i] = true;
    }

    fn has(&self, is: impl Fn(&str) -> bool) -> bool {
        self.now.iter().zip(&self.base).any(|(a, b)| a != b && is(a.block().name()))
    }
}

// ---------------- 找地方 ----------------

/// 找地方用的格点：世界坐标 (64i + 32, 64j + 32)，i、j 从 −64 到 63，离原点近的在前。
static GRID: LazyLock<Vec<(i32, i32, BiomeKey)>> = LazyLock::new(|| {
    let mut all: Vec<_> = (-64..64)
        .flat_map(|j| (-64..64).map(move |i| (i * 64 + 32, j * 64 + 32)))
        .map(|(x, z)| (x, z, DIRECT.noise_biome(x >> 2, 16, z >> 2)))
        .collect();
    all.sort_by_key(|&(x, z, _)| (x * x + z * z, x, z));
    all
});

/// 格点在这种群系里的区块，离原点近的在前。
fn near(biome: &'static str) -> impl Iterator<Item = At> {
    GRID.iter().filter(move |p| p.2.name() == biome).map(|p| (p.0 >> 4, p.1 >> 4))
}

/// [`GRID`] 以外的，每隔 256 格一点，一圈一圈找到 16384 格远：暖海这种少的群系用。
fn beyond(biome: &'static str) -> impl Iterator<Item = At> {
    let ring = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |z| (x, z))).filter(move |(x, z)| x.abs().max(z.abs()) == r);
    let points = (17..=64).flat_map(ring).map(|(x, z)| (x * 256, z * 256));
    points.filter(move |&(x, z)| DIRECT.noise_biome(x >> 2, 16, z >> 2).name() == biome).map(|(x, z)| (x >> 4, z >> 4))
}

/// 对照区块每一列最高的实心方块（水不算），下标 x + z*16。
fn tops(c: &Chunk) -> [i32; 256] {
    std::array::from_fn(|i| {
        let solid = |&y: &i32| {
            let b = c.get(i % 16, y, i / 16);
            !b.is_air() && !b.is_fluid()
        };
        (MIN_Y..=MAX_Y).rev().find(solid).expect("一整列都没有实心方块")
    })
}

/// 地面上面一格的群系整个区块都是这一种（逐方块看，边界的抖动也算进去）。
fn whole((cx, cz): At, biome: &str) -> bool {
    let known: RefCell<HashMap<At, Rc<ChunkBiomes>>> = RefCell::default();
    let chunk = |x, z| known.borrow_mut().entry((x, z)).or_insert_with(|| Rc::new(DIRECT.chunk_biomes(x, z))).clone();
    // 先看四分之一格的，便宜
    let here = chunk(cx, cz);
    if !(0..16).all(|q| here.get(cx * 4 + q % 4, 16, cz * 4 + q / 4).name() == biome) {
        return false;
    }
    let tops = tops(&DIRECT.generate(cx, cz));
    (0..256).all(|i| DIRECT.biome_with(cx * 16 + i % 16, tops[i as usize] + 1, cz * 16 + i / 16, chunk).name() == biome)
}

/// 离原点最近的 `n` 个整个是这种群系的区块；不够就失败。
fn whole_chunks(biome: &'static str, n: usize) -> Vec<At> {
    let list: Vec<At> = near(biome).filter(|&c| whole(c, biome)).take(n).collect();
    assert_eq!(list.len(), n, "前提：种子 {SEED} 在原点附近要有 {n} 个整个是 {biome} 的区块");
    list
}

/// 一片的边长（区块）。
const PATCH: i32 = 12;

/// 12×12 个区块、基本都是这种群系的一片，给西北角的区块。
/// 先粗看：中心和周围隔 4 个区块的 3×3 个点都是这种群系；再数 144 个区块中心（y = 64）有几个是。
/// 粗看过了的前 24 处里，取第一处 144 个全是的，没有就取最多的；不到四分之三（108 个）就失败。
fn patch(biome: &'static str) -> At {
    let key = BiomeKey::of(biome);
    let is = |cx: i32, cz: i32| DIRECT.noise_biome(cx * 4 + 2, 16, cz * 4 + 2) == key;
    let coarse = |&(cx, cz): &At| (0..9).all(|i| is(cx + (i % 3 - 1) * 4, cz + (i / 3 - 1) * 4));
    let score = |(cx, cz): At| (0..PATCH * PATCH).filter(|&i| is(cx - PATCH / 2 + i % PATCH, cz - PATCH / 2 + i / PATCH)).count();
    let mut best: Option<(usize, At)> = None;
    for c in near(biome).chain(beyond(biome)).filter(coarse).take(24) {
        let n = score(c);
        match best {
            Some((most, _)) if most >= n => {}
            _ => best = Some((n, c)),
        }
        if n == (PATCH * PATCH) as usize {
            break;
        }
    }
    let (n, (cx, cz)) = best.unwrap_or_else(|| panic!("前提：种子 {SEED} 找不到 {PATCH}×{PATCH} 个区块的 {biome}"));
    assert!(n >= 108, "前提：种子 {SEED} 最好的一片 {PATCH}×{PATCH} 里只有 {n} 个区块的中心是 {biome}");
    (cx - PATCH / 2, cz - PATCH / 2)
}

/// 森林的一片，见 [`patch`]。
static FOREST_PATCH: LazyLock<At> = LazyLock::new(|| patch("minecraft:forest"));
/// 丛林的一片。
static JUNGLE_PATCH: LazyLock<At> = LazyLock::new(|| patch("minecraft:jungle"));

/// 西北角在 (ox, oz) 的一片里的区块，先 z 后 x。
fn patch_chunks((ox, oz): At) -> Vec<At> {
    (0..PATCH * PATCH).map(|i| (ox + i % PATCH, oz + i / PATCH)).collect()
}

struct Site {
    what: &'static str,
    c: At,
    reference: Reference,
}

/// 森林、丛林、雪原、暖海、沙漠各一个区块；前提在这里就核对过。
static SITES: LazyLock<[Site; 5]> = LazyLock::new(|| {
    let find = |what, biome: &'static str, is: &dyn Fn(&Reference) -> bool| {
        let mut tried = 0;
        for c in near(biome).chain(beyond(biome)).filter(|&c| whole(c, biome)).take(40) {
            tried += 1;
            let reference = Reference::new(c);
            if is(&reference) {
                return Site { what, c, reference };
            }
        }
        panic!("前提：种子 {SEED} 在原点附近找不到合适的{what}区块（整个是这种群系的看了 {tried} 个）");
    };
    let tree = |r: &Reference| r.has(|n| n.ends_with("_log")) && r.has(|n| n.ends_with("_leaves"));
    [
        find("森林", "minecraft:forest", &tree),
        find("丛林", "minecraft:jungle", &tree),
        find("雪原", "minecraft:snowy_plains", &|r| r.has(|n| n == "minecraft:snow")),
        find("暖海", "minecraft:warm_ocean", &|r| r.has(|n| n.contains("_coral") || n.ends_with("seagrass"))),
        find("沙漠", "minecraft:desert", &|r| r.has(|n| n == "minecraft:cactus" || n == "minecraft:dead_bush")),
    ]
});

fn site(what: &str) -> &'static Site {
    SITES.iter().find(|s| s.what == what).unwrap()
}

// ---------------- 原版世界里有地表的地物 ----------------

/// vanilla-features / 原版世界里有地表的地物 / 和手算的一致
#[test]
fn same_as_by_hand() {
    let mut known: HashMap<(State, BlockId), bool> = HashMap::new();
    let mut errors = Vec::new();
    for s in SITES.iter() {
        let c = column(&TERRAIN, s.c);
        assert_eq!((c.height.min_y(), c.height.max_y()), (MIN_Y, MAX_Y), "{}：列的高度", s.what);
        let (mut wrong, mut first) = (0, Vec::new());
        for (x, y, z) in cells() {
            let (want, got) = (s.reference.get(x as i32, y, z as i32), c.get(x, y, z));
            if !*known.entry((want, got)).or_insert_with(|| matches(want, got)) {
                wrong += 1;
                if first.len() < 8 {
                    // 两边的默认状态可能不一样，属性全写出来
                    let props = &reg().block(got).props;
                    let list = |get: &dyn Fn(&str) -> Option<&'static str>| props.iter().map(|p| format!("{}={}", p.name, get(p.name).unwrap_or("没有"))).collect::<Vec<_>>().join(",");
                    let (a, b) = (list(&|k| want.get(k)), list(&|k| reg().get(got, k)));
                    first.push(format!("  ({x}, {y}, {z})：要 {}[{a}]，是 {}[{b}]", engine_name(want), ident(got)));
                }
            }
        }
        println!("{} 区块 {:?}：地物改了 {} 格，上半株写不下的 {} 次", s.what, s.c, s.reference.now.iter().zip(&s.reference.base).filter(|(a, b)| a != b).count(), s.reference.orphans);
        if wrong > 0 {
            errors.push(format!("{} 区块 {:?} 有 {wrong} 格不一样：\n{}", s.what, s.c, first.join("\n")));
        }
        match s.what {
            "森林" | "丛林" => assert!(count(&c, is_log) > 0 && count(&c, is_leaves) > 0, "{}要有树干和树叶", s.what),
            "暖海" => assert!(count(&c, is_reef) > 0, "暖海要有珊瑚或海草"),
            _ => {}
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// vanilla-features / 原版世界里有地表的地物 / 雪和冰
#[test]
fn snow_and_ice() {
    let s = site("雪原");
    let c = column(&TERRAIN, s.c);
    let mut open = 0;
    for i in 0..256 {
        let (x, z) = (i % 16, i / 16);
        let top = (MIN_Y..=MAX_Y).rev().find(|&y| c.get(x, y, z) != AIR).expect("一整列都是空气");
        let snow = ident(c.get(x, top, z)) == "minecraft:snow";
        // 头顶除了雪层没有别的东西的那个方块
        let y = if snow { top - 1 } else { top };
        let ground = c.get(x, y, z);
        if ident(ground) != "minecraft:grass_block" {
            continue;
        }
        open += 1;
        assert!(snow, "({x}, {y}, {z}) 的草方块头顶没有东西，上面却没有雪层");
        assert!(reg().is(ground, "snowy", "true"), "({x}, {y}, {z}) 雪层底下的草方块 snowy 要是 true");
    }
    assert!(open >= 100, "前提：雪原区块 {:?} 里头顶没有东西的草方块只有 {open} 个", s.c);

    // 放地物之前海面全是水、没有冰的一个区块
    let frozen = ["minecraft:frozen_river", "minecraft:frozen_ocean", "minecraft:deep_frozen_ocean"];
    let at_sea = |c: &Chunk, name: &str| (0..256usize).filter(|&i| c.get(i % 16, SEA, i / 16).name() == name).count();
    let place = frozen.into_iter().flat_map(near).find(|&(cx, cz)| {
        let c = DIRECT.generate(cx, cz);
        at_sea(&c, "minecraft:water") >= 128 && at_sea(&c, "minecraft:ice") == 0
    });
    let place = place.unwrap_or_else(|| panic!("前提：种子 {SEED} 在原点附近找不到冻河或冻洋的区块"));
    let c = column(&TERRAIN, place);
    let ice = (0..256usize).filter(|&i| ident(c.get(i % 16, SEA, i / 16)) == "minecraft:ice").count();
    assert!(ice > 0, "冻河或冻洋的区块 {place:?} 在 y = {SEA} 没有冰");
}

/// vanilla-features / 原版世界里有地表的地物 / 不改地下
#[test]
fn underground_untouched() {
    for s in SITES.iter() {
        let (with, without) = (column(&TERRAIN, s.c), column(&BARE, s.c));
        assert!(cells().any(|(x, y, z)| with.get(x, y, z) != without.get(x, y, z)), "前提：{} 区块 {:?} 的两种结果要有不同", s.what, s.c);
        for i in 0..256usize {
            let (x, z) = (i % 16, i / 16);
            let ground = |&y: &i32| {
                let b = without.get(x, y, z);
                b != AIR && reg().state(b).fluid == 0
            };
            let top = (MIN_Y..=MAX_Y).rev().find(ground).expect("一整列都没有地面");
            assert!(top - 32 > MIN_Y, "前提：地面往下 32 格还在世界里");
            for y in MIN_Y..=top - 32 {
                assert_eq!(with.get(x, y, z), without.get(x, y, z), "{} 区块 {:?} 的 ({x}, {y}, {z})，地面在 {top}", s.what, s.c);
            }
        }
    }
}

/// vanilla-features / 原版世界里有地表的地物 / 可疑的沙子
#[test]
fn suspicious_sand_is_sand() {
    let log = Capture::start();
    assert_eq!(block_for("minecraft:suspicious_sand"), SAND, "要对成沙子");
    assert_eq!(ident(SAND), "minecraft:sand");
    assert!(!log.has("suspicious_sand"), "不该有警告：{:?}", log.lines());
}

// ---------------- 清单怎么叠 ----------------

/// 模组以外的一条改动，写在 (x, 70, 5)。
fn write(step: u8, x: i32, name: &str) -> Write {
    let block = block_for(name);
    assert_eq!(ident(block), name, "前提：引擎要有 {name}");
    Write { step, cell: cell(x, 70, 5), block, always: false }
}

/// 空的一列按次序写上这些改动。
fn stack(mut writes: Vec<Write>) -> Column {
    let mut c = Column::with_height(LevelHeight::new(MIN_Y, ROWS as i32).unwrap());
    write_all(&mut c, &mut writes);
    c
}

const LOG: &str = "minecraft:oak_log";
const LEAVES: &str = "minecraft:oak_leaves";

/// vanilla-features / 清单怎么叠 / 树干和树叶
#[test]
fn trunk_beats_leaves() {
    // x = 3 先树干后树叶，x = 4 反过来；前两条是第一张清单的
    let c = stack(vec![write(9, 3, LOG), write(9, 4, LEAVES), write(9, 3, LEAVES), write(9, 4, LOG)]);
    assert_eq!(ident(c.get(3, 70, 5)), LOG, "先写树干再写树叶");
    assert_eq!(ident(c.get(4, 70, 5)), LOG, "先写树叶再写树干");
}

/// vanilla-features / 清单怎么叠 / 草和雪顶不掉树干
#[test]
fn trunk_beats_grass_and_snow() {
    let c = stack(vec![write(9, 3, LOG), write(9, 3, "minecraft:short_grass"), write(10, 3, "minecraft:snow")]);
    assert_eq!(ident(c.get(3, 70, 5)), LOG);
}

/// vanilla-features / 清单怎么叠 / 不留半截的植物
#[test]
fn no_half_plants() {
    // 256×256 格一片，里面 4×4 个格点：森林和平原各占四个以上，离原点最近的
    let mut tiles: BTreeMap<At, [usize; 2]> = BTreeMap::new();
    for (x, z, b) in GRID.iter() {
        let n = tiles.entry((x.div_euclid(256), z.div_euclid(256))).or_default();
        n[0] += (b.name() == "minecraft:forest") as usize;
        n[1] += (b.name() == "minecraft:plains") as usize;
    }
    let mixed = tiles.iter().filter(|(_, n)| n[0] >= 4 && n[1] >= 4).map(|(t, _)| *t).min_by_key(|t| (t.0 * t.0 + t.1 * t.1, *t));
    let (tx, tz) = mixed.expect("前提：找不到有森林也有平原的一片");
    let list: Vec<At> = (0..256).map(|i| (tx * 16 + i % 16, tz * 16 + i / 16)).collect();

    let half = |id: BlockId| if ident(id).ends_with("_door") { None } else { reg().get(id, "half").filter(|h| matches!(*h, "upper" | "lower")) };
    let mut plants = 0;
    for (c, at) in columns(&TERRAIN, &list).iter().zip(&list) {
        for (x, y, z) in cells() {
            let id = c.get(x, y, z);
            let Some(h) = half(id) else { continue };
            let (y2, want) = if h == "lower" { (y + 1, "upper") } else { (y - 1, "lower") };
            let other = c.get(x, y2, z);
            assert!(
                reg().same_block(id, other) && half(other) == Some(want),
                "区块 {at:?} 的 ({x}, {y}, {z}) 是 {}，({x}, {y2}, {z}) 却是 {}",
                world::name_of(id),
                world::name_of(other)
            );
            plants += (h == "lower") as usize;
        }
    }
    assert!(plants >= 20, "前提：这一片里两格高的植物只有 {plants} 株");
}

// ---------------- 边界上的树不长在邻居的树冠底下 ----------------

/// vanilla-features / 边界上的树不长在邻居的树冠底下 / 整片里没有长在前面邻居树冠底下的树
#[test]
fn no_trees_under_earlier_canopies() {
    for (what, (ox, oz)) in [("森林", *FOREST_PATCH), ("丛林", *JUNGLE_PATCH)] {
        let area = patch_chunks((ox, oz));
        let inside = |c: At| (ox..ox + PATCH).contains(&c.0) && (oz..oz + PATCH).contains(&c.1);
        // 这片和片外一圈的清单：判断去不去掉要排在前面的邻居的，查同一格有没有别的清单写过要树干底周围九张
        let mut direct = Direct::default();
        direct.prepare((0..(PATCH + 2) * (PATCH + 2)).map(|i| (ox - 1 + i % (PATCH + 2), oz - 1 + i / (PATCH + 2))));
        let made: HashMap<At, Arc<Column>> = area.iter().copied().zip(columns(&TERRAIN, &area)).collect();

        // 看的树：树干底在这片以内，树干底那一格在清单里是它自己写的
        // total 看的树；removed 该去掉的，其中 same 棵别的清单在树干底写了一样的方块（不查）；
        // kept 不该去掉而且查了的；shared 不该去掉、但别的清单也写了树干底那一格的（不查）
        let (mut total, mut removed, mut same, mut kept, mut shared) = (0usize, 0usize, 0usize, 0usize, 0usize);
        for &a in &area {
            let list = direct.list(a);
            let gone = direct.dropped(a);
            assert_eq!(gone.len(), list.plants.len());
            for (k, p) in list.plants.iter().enumerate() {
                let home = (p.x >> 4, p.z >> 4);
                if !inside(home) {
                    continue;
                }
                let Some(own) = list.change(p.x, p.y, p.z).filter(|c| c.plant as usize == k + 1) else { continue };
                total += 1;
                let (x, z) = ((p.x & 15) as usize, (p.z & 15) as usize);
                let got = made[&home].get(x, p.y, z);
                // 树干底所在区块周围九张清单里，别的清单在这一格的改动
                let mut others = (0..9).map(|i| (home.0 + i % 3 - 1, home.1 + i / 3 - 1)).filter(|&b| b != a).filter_map(|b| direct.list(b).change(p.x, p.y, p.z));
                let tree = format!("{what}：区块 {a:?} 的清单里第 {} 棵树，树干底 ({}, {}, {}) 写的是 {}，列里是 {}", k + 1, p.x, p.y, p.z, own.state.name(), world::name_of(got));
                if gone[k] {
                    removed += 1;
                    // 别的清单在这一格写了一样的方块，列里有它不说明这棵树没去掉
                    if others.any(|c| c.state == own.state) {
                        same += 1;
                        continue;
                    }
                    assert!(!matches(own.state, got), "{tree}：该去掉的树还在");
                } else {
                    // 别的清单在这一格写了不能被替换的方块（另一棵树的树干），照「清单怎么叠」留下的不一定是它；
                    // 写的是草、落叶、雪这些能被替换的，顶不掉树干，照查
                    if others.any(|c| !c.state.can_be_replaced()) {
                        shared += 1;
                        continue;
                    }
                    assert!(matches(own.state, got), "{tree}：不该去掉的树不在");
                    kept += 1;
                }
            }
        }
        println!("{what} 西北角 ({ox}, {oz}) 的 {PATCH}×{PATCH} 个区块：看了 {total} 棵树，该去掉的 {removed} 棵（{same} 棵没法查），不该去掉的查了 {kept} 棵、跳过 {shared} 棵");
        assert!(total >= 50, "前提：{what}这一片里看的树只有 {total} 棵");
        assert!(removed - same >= 2, "{what}这一片里该去掉、查过的树要不止一棵，只有 {} 棵（另有 {same} 棵没法查）", removed - same);
        assert!(kept >= 2, "{what}这一片里不该去掉、查过的树要不止一棵，只有 {kept} 棵");
        assert!(shared * 10 <= kept + shared, "{what}这一片里不该去掉的树跳过了 {shared} 棵，超过一成（查了 {kept} 棵）");
        assert!(same * 10 <= removed, "{what}这一片里该去掉的树有 {same} 棵没法查，超过一成（一共 {removed} 棵）");
    }
}

/// 花多树也多的群系：找树干缺口的地方。
const FLOWERY: [&str; 6] = ["minecraft:birch_forest", "minecraft:flower_forest", "minecraft:meadow", "minecraft:plains", "minecraft:cherry_grove", "minecraft:forest"];

/// vanilla-features / 边界上的树不长在邻居的树冠底下 / 树干没有缺口
#[test]
fn trunks_have_no_gaps() {
    let mut broken: BTreeMap<String, usize> = BTreeMap::new();
    let mut shown = Vec::new();
    for biome in FLOWERY {
        // 离原点最近的 24 处，各看 3×3 个区块
        let mut area: Vec<At> = near(biome).chain(beyond(biome)).take(24).flat_map(|(x, z)| (0..9).map(move |i| (x + i % 3 - 1, z + i / 3 - 1))).collect();
        assert_eq!(area.len(), 216, "前提：找不到 24 处 {biome}");
        area.sort();
        area.dedup();
        let mut direct = Direct::default();
        direct.prepare(area.iter().flat_map(|&(x, z)| (0..9).map(move |i| (x + i % 3 - 1, z + i / 3 - 1))));
        let (mut trees, mut gaps) = (0usize, 0usize);
        for (&c, col) in area.iter().zip(columns(&TERRAIN, &area)) {
            let list = direct.list(c);
            for (k, base) in list.plants.iter().enumerate().filter(|(_, p)| (p.x >> 4, p.z >> 4) == c) {
                // 这棵树自己的、落在这个区块里的树干
                let own = list.changes.iter().filter(|w| w.plant as usize == k + 1 && is_trunk(w.state) && (w.pos.x >> 4, w.pos.z >> 4) == c);
                let got = |w: &Change| col.get((w.pos.x & 15) as usize, w.pos.y, (w.pos.z & 15) as usize);
                let (there, missing): (Vec<&Change>, Vec<&Change>) = own.partition(|w| matches(w.state, got(w)));
                // 别的清单在这一格也写了一样的原木，有它不说明这棵树在
                let around = |w: &Change| (0..9).map(|i| (c.0 + i % 3 - 1, c.1 + i / 3 - 1)).filter(|&b| b != c).any(|b| direct.list(b).change(w.pos.x, w.pos.y, w.pos.z).is_some_and(|o| o.state == w.state));
                if there.iter().all(|w| around(w)) {
                    continue; // 整棵没写
                }
                trees += 1;
                // 换成了别的树的原木的不算缺口：原版的树也能从别的树的原木里长过去
                let missing: Vec<&Change> = missing.into_iter().filter(|w| !is_log(got(w))).collect();
                gaps += !missing.is_empty() as usize;
                for w in missing {
                    let writer = (0..9)
                        .map(|i| (i % 3 - 1, i / 3 - 1))
                        .filter(|&d| d != (0, 0))
                        .find_map(|(dx, dz)| {
                            let other = direct.list((c.0 + dx, c.1 + dz)).change(w.pos.x, w.pos.y, w.pos.z).filter(|o| matches(o.state, got(w)))?;
                            Some(format!("{}面邻居第 {} 步写的", if BEFORE.contains(&(dx, dz)) { "前" } else { "后" }, other.step))
                        });
                    let what = format!("{}（{}，树在第 {} 步）", ident(got(w)), writer.unwrap_or("不知道谁写的".into()), w.step);
                    if shown.len() < 8 {
                        shown.push(format!("{biome} 树干底 {base:?} 的 {:?} 应该是 {}，却是 {what}", w.pos, w.state.name()));
                    }
                    *broken.entry(what).or_default() += 1;
                }
            }
        }
        println!("{biome}：{trees} 棵树，{gaps} 棵树干有缺口");
        assert!(trees >= 10, "前提：{biome} 这些区块里只有 {trees} 棵树");
    }
    assert!(broken.is_empty(), "树干有缺口：{broken:#?}\n{shown:#?}");
}

// ---------------- 地物的结果确定 ----------------

/// vanilla-features / 地物的结果确定 / 换次序和线程
#[test]
fn independent_of_order_and_threads() {
    let forest = BiomeKey::of("minecraft:forest");
    let inside = |&(cx, cz): &At| (0..36).all(|i| DIRECT.noise_biome((cx + i % 6 - 3) * 4 + 2, 16, (cz + i / 6 - 3) * 4 + 2) == forest);
    let (cx, cz) = near("minecraft:forest").find(inside).expect("前提：找不到 6×6 个区块的森林");
    let list: Vec<At> = (0..36).map(|i| (cx + i % 6 - 3, cz + i / 6 - 3)).collect();

    let first = new_terrain();
    let ordered: Vec<Arc<Column>> = list.iter().map(|&c| column(&first, c)).collect();
    drop(first);
    assert!(ordered.iter().filter(|c| count(c, is_log) > 0).count() >= 18, "前提：这一片要有一半以上的区块有树干");

    let second = new_terrain();
    let (next, start) = (AtomicUsize::new(0), Barrier::new(8));
    let reversed: HashMap<usize, Arc<Column>> = std::thread::scope(|scope| {
        let work = || {
            start.wait();
            let mut done = Vec::new();
            loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                if k >= list.len() {
                    return done;
                }
                let i = list.len() - 1 - k;
                done.push((i, column(&second, list[i])));
            }
        };
        let threads: Vec<_> = (0..8).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(reversed.len(), 36, "每个区块都要生成到");
    for (i, a) in ordered.iter().enumerate() {
        assert_same(a, &reversed[&i], &format!("区块 {:?}", list[i]));
    }
}

/// vanilla-features / 地物的结果确定 / 挤掉以后重算
#[test]
fn same_after_eviction() {
    let (cx, cz) = site("森林").c;
    let t = new_terrain();
    let before = column(&t, (cx, cz));
    // 每隔 3 个区块生成一列，牵出的清单和地形正好不重复：32×32 列要 9216 张清单、九千多个区块的地形和群系，
    // 是 design.md D2 里最大的缓存（4096）的两倍多
    for row in 0..32 {
        let list: Vec<At> = (0..32).map(|i| (cx + 100 + i * 3, cz + 100 + row * 3)).collect();
        columns(&t, &list);
    }
    assert_same(&before, &column(&t, (cx, cz)), "挤掉以后重算的森林区块");
}

/// vanilla-features / 地物的结果确定 / 一个线程和全部线程
#[test]
fn one_thread_and_all_threads() {
    let list = patch_chunks(*JUNGLE_PATCH);

    let first = new_terrain();
    let single: Vec<Arc<Column>> = list.iter().map(|&c| column(&first, c)).collect();
    drop(first);
    assert!(single.iter().filter(|c| count(c, is_log) > 0).count() >= list.len() / 2, "前提：这一片要有一半以上的区块有树干");

    let threads = std::thread::available_parallelism().expect("问不到机器有几个线程").get();
    assert!(threads >= 2, "前提：这台机器要有不止一个线程，只有 {threads} 个");
    let second = new_terrain();
    let (next, start) = (AtomicUsize::new(0), Barrier::new(threads));
    // 各线程从同一个计数器领列
    let all: HashMap<usize, Arc<Column>> = std::thread::scope(|scope| {
        let work = || {
            start.wait();
            let mut done = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= list.len() {
                    return done;
                }
                done.push((i, column(&second, list[i])));
            }
        };
        let running: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        running.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    println!("丛林西北角 {:?} 的 {PATCH}×{PATCH} 个区块：一个线程和 {threads} 个线程", *JUNGLE_PATCH);
    assert_eq!(all.len(), list.len(), "每个区块都要生成到");
    for (i, a) in single.iter().enumerate() {
        assert_same(a, &all[&i], &format!("区块 {:?}", list[i]));
    }
}

// ---------------- 去过的地方不长树 ----------------

/// vanilla-features / 去过的地方不长树 / 以前的原版世界
#[test]
fn old_world_keeps_its_chunks() {
    // 往东第 3 个区块也是有树的森林，两种结果才分得开
    let trees = |c: At| count(&column(&TERRAIN, c), is_log) > 0;
    let place = near("minecraft:forest").find(|&(cx, cz)| [(cx, cz), (cx + 3, cz)].into_iter().all(|c| whole(c, "minecraft:forest") && trees(c)));
    let (cx, cz) = place.expect("前提：找不到隔 3 个区块都有树的森林");

    // 存盘再读回来的生成记录
    let past = Generated::decode(&Generated::legacy([(cx, cz)]).encode()).unwrap();
    assert_eq!((past.set_of((cx, cz)), past.set_of((cx + 3, cz))), (Some(&Vec::new()), None), "前提：只记了一个区块，名单是空的");
    let t = build(true, &past, None);
    assert_same(&column(&t, (cx, cz)), &column(&BARE, (cx, cz)), "去过的区块和没有地物的");
    assert_same(&column(&t, (cx + 3, cz)), &column(&TERRAIN, (cx + 3, cz)), "没去过的区块和没有记录时的");
}

/// 已装饰的列继续按现行算法生成。用深暗之域的列和已有地表地物的列共同验证旧标记。
#[test]
fn decorated_world_uses_current_features() {
    let deep = (11, -11);
    assert_eq!(DIRECT.noise_biome(deep.0 * 4 + 2, -10, deep.1 * 4 + 2).name(), "minecraft:deep_dark");
    let forest = near("minecraft:forest").find(|&c| count(&column(&TERRAIN, c), is_log) > 0).expect("森林里有树");
    let mut record = Generated::default();
    record.set_current(vec![world::vanilla::SURFACE_FEATURES.to_owned()]);
    for c in [deep, forest] {
        record.mark(c);
    }
    let past = Generated::decode(&record.encode()).unwrap();
    let reopened = build(true, &past, None);
    for c in [deep, forest] {
        assert_same(&column(&reopened, c), &column(&TERRAIN, c), "带地表装饰标记的旧列和新列");
    }
}

// ---------------- 原版世界里的模组地物 ----------------

/// 把原点正下方地面往下 5 格的方块抄到地面上面一格。
struct CopyUp;

impl Feature for CopyUp {
    fn place(&self, level: &mut WorldGenLevel, _: &mut RandomSource, o: IVec3) -> bool {
        let above = level.height(o.x, o.z);
        let block = level.block(IVec3::new(o.x, above - 1 - 5, o.z));
        level.set_block(IVec3::new(o.x, above, o.z), block)
    }
}

/// 整个区块地面上面一格都铺上矮草丛。
struct Carpet(BlockId);

impl Feature for Carpet {
    fn place(&self, level: &mut WorldGenLevel, _: &mut RandomSource, o: IVec3) -> bool {
        for i in 0..256 {
            let (x, z) = ((o.x >> 4) * 16 + i % 16, (o.z >> 4) * 16 + i / 16);
            level.set_block(IVec3::new(x, level.height(x, z), z), self.0);
        }
        true
    }
}

fn copy_up(_: &Value, _: &FeatureLookup) -> Result<Box<dyn Feature>, String> {
    Ok(Box::new(CopyUp))
}

fn carpet(_: &Value, l: &FeatureLookup) -> Result<Box<dyn Feature>, String> {
    Ok(Box::new(Carpet(l.block_state(&"minecraft:short_grass".into())?)))
}

/// 原版世界加一个模组地物：每个区块一次，原点在区块的角上。
fn modded(kind: &str, biome: &str, step: &str) -> Terrain {
    let id = format!("rmc_test_f:{kind}");
    let types = [("copy_up", copy_up as fn(&Value, &FeatureLookup) -> _), ("carpet", carpet)].map(|(n, f)| (Identifier::of("rmc_test_f", n).unwrap(), f));
    let file = |json| [JsonFile { id: id.clone(), at: id.clone(), json }];
    let mut b = Builder::new(reg(), &types, &file(json!({ "type": id })), &file(json!({ "feature": id, "placement": [] })));
    assert!(b.has(&id), "前提：地物 {id} 要读得进来");
    let step = STEPS.iter().position(|s| *s == step).expect("没有这个步骤");
    b.biome_rule(&[biome.to_string()], &[step], &id, true);
    build(true, &Generated::default(), Some(b.finish().expect("前提：建得出地物表")))
}

/// vanilla-features / 原版世界里的模组地物 / 读到真正的方块
#[test]
fn mod_feature_reads_real_blocks() {
    let t = modded("copy_up", "minecraft:desert", "top_layer_modification");
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for (cx, cz) in whole_chunks("minecraft:desert", 24) {
        let direct = DIRECT.generate(cx, cz);
        let top = tops(&direct)[0];
        let want = State::from_levelgen(direct.get(0, top - 5, 0)).expect("方块表里要有它");
        let got = column(&t, (cx, cz)).get(0, top + 1, 0);
        assert!(matches(want, got), "区块 ({cx}, {cz})：地面 y = {top}，往下 5 格是 {}，抄出来的是 {}", want.name(), world::name_of(got));
        *seen.entry(want.block().name()).or_default() += 1;
    }
    // 只有沙子的话，读每格地面的近似也可能碰巧对
    assert!(seen.keys().any(|n| *n != "minecraft:sand"), "前提：地面往下 5 格不能全是沙子：{seen:?}");
}

/// vanilla-features / 原版世界里的模组地物 / 步骤的先后
#[test]
fn mod_feature_follows_the_steps() {
    let early = modded("carpet", "minecraft:forest", "local_modifications");
    let late = modded("carpet", "minecraft:forest", "top_layer_modification");
    let (mut trunks, mut laid) = (0, 0);
    for c in whole_chunks("minecraft:forest", 8) {
        let tops = tops(&DIRECT.generate(c.0, c.1));
        let [plain, early, late] = [&*TERRAIN, &early, &late].map(|t| column(t, c));
        for i in 0..256usize {
            let (x, y, z) = (i % 16, tops[i] + 1, i / 16);
            let [plain, early, late] = [&plain, &early, &late].map(|c| c.get(x, y, z));
            laid += (ident(early) == "minecraft:short_grass") as usize;
            if is_log(plain) {
                trunks += 1;
                assert!(is_log(early), "区块 {c:?} 的 ({x}, {y}, {z})：加在 local_modifications 时要还是树干，是 {}", world::name_of(early));
                assert_eq!(ident(late), "minecraft:short_grass", "区块 {c:?} 的 ({x}, {y}, {z})：加在 top_layer_modification 时要是矮草丛");
            }
        }
    }
    assert!(trunks >= 10, "前提：地面上面一格是树干的只有 {trunks} 格");
    assert!(laid >= 256, "前提：加在 local_modifications 的地物真的铺了草，只有 {laid} 格");
}

// ---------------- 蜂巢里有蜜蜂 ----------------

/// vanilla-features / 蜂巢里有蜜蜂 / 一片里的蜂巢
#[test]
fn nests_match_the_blocks() {
    let biomes = ["minecraft:plains", "minecraft:sunflower_plains", "minecraft:flower_forest", "minecraft:meadow", "minecraft:cherry_grove"];
    let mut found = 0;
    // 每批每种群系 16 个区块
    for batch in 0..20 {
        let list: Vec<At> = biomes.into_iter().flat_map(|b| near(b).skip(batch * 16).take(16)).collect();
        if list.is_empty() {
            break;
        }
        for (c, &(cx, cz)) in columns(&TERRAIN, &list).iter().zip(&list) {
            let nest = |&(x, y, z): &(usize, i32, usize)| ident(c.get(x, y, z)) == "minecraft:bee_nest";
            let sorted = |mut v: Vec<[i32; 3]>| {
                v.sort();
                v
            };
            let want = sorted(cells().filter(nest).map(|(x, y, z)| [cx * 16 + x as i32, y, cz * 16 + z as i32]).collect());
            let got = sorted(TERRAIN.nests(cx, cz).into_iter().map(|p| p.to_array()).collect());
            assert_eq!(got, want, "区块 ({cx}, {cz}) 报的蜂巢（左）和列里的 bee_nest（右）");
            found += want.len();
        }
        if found > 0 {
            break;
        }
    }
    assert!(found > 0, "前提：这些群系里一个蜂巢也没找到");
}
