//! 数据包和模组 jar 里的拼图式结构（openspec 变更 terrain-structures，design.md D2～D5、D7、D9），和写死在代码里的
//! 沉船、宝藏（vanilla-structures，design.md D2～D4）。
//!
//! 原版地形有两层：没结构的（`super` 里原来那一套）和有结构的（这里）。有结构的一层 = 地形的密度加上 `Beardifier`、
//! 写进结构的方块、再在上面装饰。碰不到结构的区块两层是同一份，直接用没结构那层的。
//!
//! 起点照 26.3 `ChunkGenerator.createStructures`，放进区块照 `StructureStart.placeInChunk`。和原版不一样的
//! （design.md D4）：结构的方块全部先于群系的地物写；引擎没有的方块不写。结构里的地物片照原版和模板交错着放
//! （openspec 变更 vanilla-extra-villages，design.md D2）。

use super::NoiseBasedChunkGenerator as Gen;
use super::cache::Cache;
use super::decor::{Job, Lists, Task, Write, column_writes};
use super::known_block;
use crate::biome::{SpawnBox, SpawnEntry, SpawnOverride};
use crate::generator::{Baked, BlockData, Compound, FoundStructure, Mob, NbtTag, Placed};
use crate::height::cell;
use crate::{AIR, BlockId, Identifier};
use levelgen::SamplerContext;
use levelgen::feature::{FeatureChunk, Region, State, TemplateBlock, WorldGenLevel, WorldgenRandom, place_blocks, place_treasure};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use structure::placement::{Rings, ring_cache};
mod sculk;
use structure::{
    Beardifier, BlockPos, BlockTable, BoundingBox, ChunkGeneratorStructureState, ChunkPos, CodedPiece, Heightmap, Pack, PiecePart, ShipPiece, StructureData, StructurePlacement,
    StructureStart, Terrain, WorldView,
};

/// 一个结构的起点管到周围几个区块（原版 `StructureStart` 的引用只记到 8 个区块远，再远的那部分不放）。
pub(super) const REACH: i32 = 8;

/// 起点按 16×16 个区块一片留着。
const REGION: i32 = 4;

/// 读好的结构数据和启用的结构集。
pub(super) struct Loaded {
    data: StructureData,
    /// 启用的结构集，照注册表的次序。官方 jar 定义的只启用点了名的。
    sets: Vec<String>,
    /// 结构 → (生成步骤, 注册表里第几个)：放进区块的先后。
    rank: HashMap<Arc<str>, (u8, usize)>,
    /// 结构 → 在它的范围里换掉的生成名单；没写的不在里面。
    overrides: HashMap<Arc<str>, Arc<[SpawnOverride]>>,
}

/// 结构文件里的 `spawn_overrides`。名单写错的那个结构当作没写，记一条警告。
fn overrides(data: &StructureData) -> HashMap<Arc<str>, Arc<[SpawnOverride]>> {
    let mut out = HashMap::new();
    for id in data.all_structure_ids() {
        let Some(s) = data.kind(id).filter(|s| !s.spawn_overrides().is_empty()) else { continue };
        let one = |o: &structure::StructureSpawnOverride| {
            let spawns = o.spawns.iter().map(SpawnEntry::parse).collect::<Result<_, _>>()?;
            Ok::<_, String>(SpawnOverride { category: o.category.clone(), full: o.full, spawns })
        };
        match s.spawn_overrides().iter().map(one).collect::<Result<Arc<[_]>, _>>() {
            Ok(l) => drop(out.insert(Arc::from(id), l)),
            Err(e) => crate::log::warn_once(format!("结构 {id} 的 spawn_overrides：{e}")),
        }
    }
    out
}

/// 读官方 jar 和 `packs` 里的结构。`named` 是点名启用的官方结构集。同样的参数一个进程里只读一次。
/// 没有启用的结构集时给 `None`。
pub(super) fn load(jar: &Path, packs: &[crate::PackAt], named: &BTreeSet<Identifier>) -> Option<Arc<Loaded>> {
    if packs.is_empty() && named.is_empty() {
        return None;
    }
    type Key = (PathBuf, Vec<crate::PackAt>, BTreeSet<Identifier>);
    static LOADED: Mutex<Option<(Key, Option<Arc<Loaded>>)>> = Mutex::new(None);
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, l)) = &mut *loaded
        && k.0 == jar
        && k.2 == *named
        && k.1 == packs
    {
        // 重新列包后保留这次的来源，下次比较就能走 Arc::ptr_eq。
        k.1.clone_from_slice(packs);
        return l.clone();
    }
    let load = || {
        let mut opened = Vec::new();
        for p in packs {
            match Pack::open_at(p) {
                Ok(pack) => opened.push(pack),
                Err(e) => crate::log::warn(e),
            }
        }
        // 没有一个包带结构集（装的模组多半这样）、也没点名：官方 jar 的结构数据也不用读
        if named.is_empty() && !opened.iter().any(|p| p.has_structure_sets()) {
            return None;
        }
        // 官方 jar 排第一个：包里的池会用到它的模板和处理器
        match Pack::open(jar) {
            Ok(pack) => opened.insert(0, pack),
            Err(e) => {
                crate::log::warn(format!("{e}，不读结构"));
                return None;
            }
        }
        Some(StructureData::load(BlockTable::vanilla().clone(), opened))
    };
    let key = (jar.to_owned(), packs.to_owned(), named.clone());
    let Some(data) = load() else {
        *loaded = Some((key, None));
        return None;
    };
    for w in data.warnings() {
        crate::log::warn_once(format!("结构数据：{w}"));
    }
    for id in named.iter().filter(|id| data.structure_set(id.as_str()).is_none()) {
        crate::log::warn_once(format!("模组要启用的结构集 {id} 不在官方 jar 和数据包里"));
    }
    let on = |id: &str| data.structure_set_source(id) != Some(0) || named.iter().any(|n| n.as_str() == id);
    let sets: Vec<String> = data.structure_set_ids().into_iter().filter(|id| on(id)).map(String::from).collect();
    let rank = data.all_structure_ids().into_iter().enumerate().filter_map(|(i, id)| data.kind(id).map(|s| (Arc::from(id), (s.step(), i)))).collect();
    let overrides = overrides(&data);
    let out = (!sets.is_empty()).then(|| Arc::new(Loaded { data, sets, rank, overrides }));
    *loaded = Some((key, out.clone()));
    out
}

#[test]
fn same_pack_loads_structures_once() {
    use crate::{PackAt, PackFiles};

    struct Set {
        names: [String; 1],
        reads: AtomicU32,
    }
    impl PackFiles for Set {
        fn name(&self) -> &str {
            "test"
        }
        fn names(&self) -> &[String] {
            &self.names
        }
        fn read(&self, name: &str) -> Option<Vec<u8>> {
            assert_eq!(name, self.names[0]);
            self.reads.fetch_add(1, Ordering::Relaxed);
            Some(include_bytes!("../../tests/data/structures-pack/data/ws/worldgen/structure_set/twice_b.json").to_vec())
        }
    }

    // 用现有夹具代替官方 jar，提供 ws:twice 的定义；包另加一个结构集。
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/structures-pack");
    let set = Arc::new(Set { names: ["data/ws/worldgen/structure_set/extra.json".into()], reads: AtomicU32::new(0) });
    let packs = [PackAt::Files(set.clone())];
    let first = load(&root, &packs, &BTreeSet::new()).unwrap();
    assert!(first.sets.iter().any(|s| s == "ws:extra"));
    let second = load(&root, &packs, &BTreeSet::new()).unwrap();
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(set.reads.load(Ordering::Relaxed), 1);

    // 新的来源要读字节比内容，但不用重新解析结构集。
    let copy = Arc::new(Set { names: set.names.clone(), reads: AtomicU32::new(0) });
    let again = load(&root, &[PackAt::Files(copy.clone())], &BTreeSet::new()).unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(copy.reads.load(Ordering::Relaxed), 1);

    // 命中后再用新来源，应当直接认出同一个包，不再读字节。
    let next = load(&root, &[PackAt::Files(copy.clone())], &BTreeSet::new()).unwrap();
    assert!(Arc::ptr_eq(&first, &next));
    assert_eq!(copy.reads.load(Ordering::Relaxed), 1);
}

/// 有结构那一层里，一个碰到结构的区块。
struct Built {
    /// 模板全部写完的样子。
    chunk: Arc<FeatureChunk>,
    /// 放第一个地物片时的样子：后面还有模板时才有，装饰这个区块时从它开始，后面的模板照先后再写
    /// （[`Task::Template`]），地物片才看得到原版看到的（openspec 变更 vanilla-extra-villages，design.md D2）。
    before: Option<Arc<FeatureChunk>>,
    mobs: Vec<Mob>,
    /// 方块实体的数据，照写的先后。容器的种子还没取（是 0），取好的在这个区块的清单里（[`Lists::loot`]）。
    entities: Vec<BlockData>,
    jobs: Vec<Job>,
}

impl Built {
    /// 大约占多少内存。方块实体的 NBT 和官方数据共用，不算。
    fn bytes(&self) -> usize {
        let tasks = self.jobs.iter().flat_map(|j| &j.tasks).map(|t| {
            size_of::<Task>()
                + match t {
                    Task::Template(cells) => std::mem::size_of_val(cells.as_slice()),
                    Task::Container | Task::Feature(..) | Task::Sink | Task::Treasure { .. } => 0,
                }
        });
        self.chunk.bytes() + self.before.as_ref().map_or(0, |c| c.bytes()) + self.entities.capacity() * size_of::<BlockData>() + tasks.sum::<usize>()
    }
}

/// 一条定了高度、放好了的沉船（openspec 变更 vanilla-structures，design.md D3）。
struct Ship {
    /// 每一格放完的样子，含被它改了形状的邻居。
    cells: Vec<(BlockPos, State)>,
    /// 带数据的方块，照模板的次序。
    data: Vec<BlockData>,
    /// 记号要写上战利品表的容器，照模板的次序。
    marked: Vec<BlockData>,
    living: Vec<structure::StructureEntityInfo>,
}

impl Ship {
    /// 方块实体的 NBT 和官方数据共用，不算。
    fn bytes(&self) -> usize {
        size_of::<Self>() + size_of_val(&*self.cells) + (self.data.capacity() + self.marked.capacity()) * size_of::<BlockData>()
            + self.living.capacity() * size_of::<structure::StructureEntityInfo>()
    }
}

fn block_data(p: BlockPos, nbt: Arc<Compound>, container: bool) -> BlockData {
    BlockData { pos: [p.x, p.y, p.z], nbt, loot_seed: container.then_some(0) }
}

/// 只写了战利品表的箱子。
fn loot_chest(p: BlockPos, table: &str) -> BlockData {
    block_data(p, Arc::new(Compound::from([("LootTable".to_owned(), NbtTag::String(table.to_owned()))])), true)
}

const TREASURE_LOOT: &str = "minecraft:chests/buried_treasure";

/// 能记战利品表的容器（实现 `RandomizableContainer` 的方块实体）：箱子、木桶、潜影盒、发射器、投掷器、漏斗、合成器、饰纹陶罐。
fn holds_loot(block: &str) -> bool {
    let name = block.strip_prefix("minecraft:").unwrap_or(block);
    matches!(name, "chest" | "barrel" | "shulker_box" | "dispenser" | "dropper" | "hopper" | "crafter" | "decorated_pot")
        || name.ends_with("_shulker_box")
        || name.ends_with("_chest") && name != "ender_chest"
}

/// 能灌水的方块（`LiquidBlockContainer`，模板里只会碰到 `SimpleWaterloggedBlock`）；双层台阶灌不进（`SlabBlock.placeLiquid`）。
fn takes_water(s: State) -> bool {
    s.get("waterlogged").is_some() && s.get("type") != Some("double")
}

pub(super) struct Structures {
    loaded: Arc<Loaded>,
    rings: Rings,
    /// 维度的原点，只有 `dimension_origin` 的结构集用；第一次用到时算（要找出生点）。
    origin: OnceLock<ChunkPos>,
    /// 每片（16×16 个区块）里的全部起点。
    regions: Cache<Vec<Arc<StructureStart>>>,
    /// 起点在这个区块的沉船：(哪个结构, 船)。
    ships: Cache<Vec<(Arc<str>, Arc<Ship>)>>,
    sculk: Cache<sculk::Patches>,
    built: Cache<Built>,
    lists: Cache<Lists>,
    /// 结构的方块状态 → 地形用的方块状态的编号，第一次碰到时查。
    states: Vec<AtomicU32>,
    /// 反过来。
    back: Vec<AtomicU32>,
    all: Vec<State>,
    /// 没放的东西：引擎没有的方块（按方块名）；`地物 <名字>`：生成时官方 jar 里找不到的、`/place` 时全部的。各多少次。
    skipped: Mutex<BTreeMap<String, u64>>,
}

const UNKNOWN: u32 = u32::MAX;
const SKIP: u32 = u32::MAX - 1;

/// 结构拼接时看到的地形：没有结构的那一层（原版算高度时 `Beardifier` 是空的）。
struct Land<'a>(&'a Gen);

impl Terrain for Land<'_> {
    fn first_free_height(&self, x: i32, z: i32, heightmap: Heightmap) -> i32 {
        let (floor, surface) = self.0.noise.base_heights(&mut SamplerContext::cached(), x, z);
        match heightmap {
            Heightmap::OceanFloorWg | Heightmap::OceanFloor => floor,
            _ => surface,
        }
    }
    fn min_y(&self) -> i32 {
        self.0.height.min_y()
    }
    fn height(&self) -> i32 {
        self.0.height.height()
    }
    fn sea_level(&self) -> i32 {
        self.0.sea_level
    }
    fn biome(&self, quart_x: i32, quart_y: i32, quart_z: i32) -> &str {
        self.0.noise.noise_biome(quart_x, quart_y, quart_z).name()
    }
}

/// 处理器读的世界：正在写的这个区块。区块以外的当作空气（处理器只处理落在这个区块里的方块，读的也是那一格）。
struct View<'a> {
    s: &'a Structures,
    chunk: &'a FeatureChunk,
    seed: i64,
}

impl View<'_> {
    fn inside(&self, x: i32, z: i32) -> bool {
        [x >> 4, z >> 4] == self.chunk.pos()
    }
}

impl WorldView for View<'_> {
    fn block(&self, pos: BlockPos) -> structure::BlockState {
        if self.inside(pos.x, pos.z) { self.s.back(self.chunk.get(pos.x, pos.y, pos.z)) } else { self.s.loaded.data.blocks().air() }
    }
    fn height(&self, heightmap: Heightmap, x: i32, z: i32) -> i32 {
        if self.inside(x, z) { self.chunk.surface(heightmap, x, z) } else { self.chunk.band()[0] }
    }
    fn seed(&self) -> i64 {
        self.seed
    }
}

/// 命令放结构时处理器读的世界：生成出来的地形（有结构的一层），不看玩家后来的改动。
struct Whole<'a> {
    s: &'a Structures,
    g: &'a Gen,
}

impl WorldView for Whole<'_> {
    fn block(&self, pos: BlockPos) -> structure::BlockState {
        self.s.back(self.s.terrain(self.g, pos.x >> 4, pos.z >> 4).get(pos.x, pos.y, pos.z))
    }
    fn height(&self, heightmap: Heightmap, x: i32, z: i32) -> i32 {
        self.s.terrain(self.g, x >> 4, z >> 4).surface(heightmap, x, z)
    }
    fn seed(&self) -> i64 {
        self.g.seed as i64
    }
}

fn nine(cx: i32, cz: i32) -> [(i32, i32); 9] {
    std::array::from_fn(|i| (cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1))
}

impl Structures {
    pub fn new(loaded: Arc<Loaded>) -> Self {
        let blocks = loaded.data.blocks();
        let states = (0..blocks.block_count() as u32).map(|b| blocks.state_of(structure::BlockId(b), blocks.state_count(structure::BlockId(b)) - 1).0 + 1).max().unwrap_or(0);
        let all: Vec<State> = State::all().collect();
        Self {
            rings: ring_cache(&loaded.data),
            origin: OnceLock::new(),
            regions: Cache::new(1024),
            ships: Cache::new(256),
            sculk: Cache::new(64),
            built: Cache::new(1024),
            lists: Cache::new(1024),
            states: (0..states).map(|_| AtomicU32::new(UNKNOWN)).collect(),
            back: all.iter().map(|_| AtomicU32::new(UNKNOWN)).collect(),
            all,
            skipped: Mutex::new(BTreeMap::new()),
            loaded,
        }
    }

    pub fn data(&self) -> &StructureData {
        &self.loaded.data
    }

    pub fn work(&self) -> [crate::generator::Work; 5] {
        [
            self.regions.work("structure_regions", |r| r.capacity() * size_of::<Arc<StructureStart>>()),
            self.ships.work("structure_ships", |s| s.iter().map(|(_, s)| s.bytes()).sum()),
            self.sculk.work("structure_sculk", sculk::Patches::bytes),
            self.built.work("structure_built", Built::bytes),
            self.lists.work("structure_lists", Lists::bytes),
        ]
    }

    /// 启用的结构集，照注册表的次序。
    pub fn sets(&self) -> &[String] {
        &self.loaded.sets
    }

    /// 没放的东西和次数。
    pub fn skipped(&self) -> Vec<(String, u64)> {
        self.skipped.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(k, n)| (k.clone(), *n)).collect()
    }

    fn skip(&self, what: String) {
        *self.skipped.lock().unwrap_or_else(|e| e.into_inner()).entry(what).or_default() += 1;
    }

    /// 结构的方块状态 → 地形用的。引擎没有这种方块的给 `None`。
    fn state(&self, s: structure::BlockState) -> Option<State> {
        let slot = &self.states[s.0 as usize];
        let mut known = slot.load(Ordering::Relaxed);
        if known == UNKNOWN {
            let text = self.loaded.data.blocks().text(s);
            let name = text.split_once('[').map_or(&text[..], |(n, _)| n);
            // 引擎不分几种空气
            let (text, name) = if matches!(name, "minecraft:cave_air" | "minecraft:void_air") { ("minecraft:air", "minecraft:air") } else { (&text[..], name) };
            known = State::by_name(text).filter(|_| known_block(name)).map_or(SKIP, |st| st.index() as u32);
            slot.store(known, Ordering::Relaxed);
        }
        (known != SKIP).then(|| self.all[known as usize])
    }

    fn back(&self, s: State) -> structure::BlockState {
        let slot = &self.back[s.index()];
        let mut known = slot.load(Ordering::Relaxed);
        if known == UNKNOWN {
            let blocks = self.loaded.data.blocks();
            known = blocks.parse(&s.full_name()).unwrap_or(blocks.air()).0;
            slot.store(known, Ordering::Relaxed);
        }
        structure::BlockState(known)
    }

    /// 选址的状态。同心环的位置记在 `self.rings` 里，大家共用。
    pub fn state_for<'a>(&'a self, land: &'a dyn Terrain, g: &Gen) -> ChunkGeneratorStructureState<'a> {
        let uses_origin = || self.loaded.sets.iter().any(|s| matches!(self.loaded.data.structure_set(s).map(|s| &s.placement), Some(StructurePlacement::DimensionOrigin)));
        let origin = *self.origin.get_or_init(|| if uses_origin() { ChunkPos::new(g.noise.origin().0, g.noise.origin().1) } else { ChunkPos::new(0, 0) });
        ChunkGeneratorStructureState::with_rings(&self.loaded.data, land, g.seed as i64, origin, &self.rings)
    }

    /// 一片里的全部起点，按区块 (z, x)、再按结构集的次序（26.3 `ChunkGenerator.createStructures`）。
    fn region(&self, g: &Gen, rx: i32, rz: i32) -> Arc<Vec<Arc<StructureStart>>> {
        self.regions.get(rx, rz, || {
            profile::zone!("vanilla_structure_starts");
            let land = Land(g);
            let state = self.state_for(&land, g);
            let mut out: Vec<Arc<StructureStart>> = Vec::new();
            for cz in rz << REGION..(rz + 1) << REGION {
                for cx in rx << REGION..(rx + 1) << REGION {
                    let here = self.each_set(|set| state.create_structure(set, ChunkPos::new(cx, cz)));
                    out.extend(here.into_iter().map(|(_, start)| Arc::new(start)));
                }
            }
            out
        })
    }

    /// 一个区块里照次序问每个启用的结构集放了什么；集里的结构已经在这个区块有起点了（别的集放的），整个集跳过。
    fn each_set<T>(&self, start: impl Fn(&str) -> Option<(Arc<str>, T)>) -> Vec<(Arc<str>, T)> {
        let mut out: Vec<(Arc<str>, T)> = Vec::new();
        for set in &self.loaded.sets {
            let members = &self.loaded.data.structure_set(set).expect("启用的结构集都在").structures;
            if !out.iter().any(|(s, _)| members.iter().any(|(m, _)| m == s)) {
                out.extend(start(set));
            }
        }
        out
    }

    /// [`Self::starts_at`] 有哪些结构，不拼片，也不建整片的起点。
    pub fn ids_at(&self, g: &Gen, cx: i32, cz: i32) -> Vec<Arc<str>> {
        let land = Land(g);
        self.ids(&self.state_for(&land, g), ChunkPos::new(cx, cz))
    }

    fn ids(&self, state: &ChunkGeneratorStructureState, c: ChunkPos) -> Vec<Arc<str>> {
        self.each_set(|set| Some((state.structure_at(set, c)?, ()))).into_iter().map(|(id, ())| id).collect()
    }

    /// 起点在这个区块的结构。
    pub fn starts_at(&self, g: &Gen, cx: i32, cz: i32) -> Vec<Arc<StructureStart>> {
        self.region(g, cx >> REGION, cz >> REGION).iter().filter(|s| (s.chunk.x, s.chunk.z) == (cx, cz)).cloned().collect()
    }

    /// 区块 `x0..=x1`、`z0..=z1` 里碰得到的结构：包围盒盖到其中某个区块，而且那个区块离起点不超过 [`REACH`]。
    fn touching(&self, g: &Gen, [x0, z0]: [i32; 2], [x1, z1]: [i32; 2], mut each: impl FnMut(&Arc<StructureStart>)) {
        for rz in (z0 - REACH) >> REGION..=(z1 + REACH) >> REGION {
            for rx in (x0 - REACH) >> REGION..=(x1 + REACH) >> REGION {
                for s in self.region(g, rx, rz).iter() {
                    let b = &s.bounding_box;
                    let x = (b.min.x >> 4).max(x0).max(s.chunk.x - REACH) <= (b.max.x >> 4).min(x1).min(s.chunk.x + REACH);
                    let z = (b.min.z >> 4).max(z0).max(s.chunk.z - REACH) <= (b.max.z >> 4).min(z1).min(s.chunk.z + REACH);
                    if x && z {
                        each(s);
                    }
                }
            }
        }
    }

    /// 周围 `r` 个区块以内有没有碰到结构的区块。
    pub fn near(&self, g: &Gen, cx: i32, cz: i32, r: i32) -> bool {
        let mut any = false;
        self.touching(g, [cx - r, cz - r], [cx + r, cz + r], |_| any = true);
        any
    }

    /// 碰到这个区块的结构，照放的先后：生成步骤、结构在注册表里的次序、同一种的照 [`super::start_order`]。
    pub fn refs(&self, g: &Gen, cx: i32, cz: i32) -> Vec<Arc<StructureStart>> {
        let mut out = Vec::new();
        self.touching(g, [cx, cz], [cx, cz], |s| out.push(s.clone()));
        out.sort_by_key(|s| (self.loaded.rank.get(&s.structure).copied().unwrap_or((u8::MAX, usize::MAX)), s.chunk.x, s.chunk.z));
        out.chunk_by(|a, b| a.structure == b.structure).flat_map(|same| super::start_order::sort(same.to_vec(), |s| [s.chunk.x, s.chunk.z])).collect()
    }

    fn built(&self, g: &Gen, cx: i32, cz: i32) -> Option<Arc<Built>> {
        let refs = self.refs(g, cx, cz);
        if refs.is_empty() {
            return None;
        }
        if let Some(b) = self.built.peek(cx, cz) {
            return Some(b);
        }
        // 先把要用的备好，再去占位置（`Cache::get` 说的）
        let plain = g.bare(cx, cz);
        let _ready = g.chunk_biomes_many(&nine(cx, cz));
        let ships: Vec<Option<Arc<Ship>>> = refs.iter().map(|s| self.ship(g, s)).collect();
        Some(self.built.get(cx, cz, || self.build(g, cx, cz, &refs, &ships, &plain)))
    }

    /// 沉船的起点放好的船；别的结构给 `None`。
    fn ship(&self, g: &Gen, start: &StructureStart) -> Option<Arc<Ship>> {
        let Some(CodedPiece::Ship(_)) = &start.coded else { return None };
        let (cx, cz) = (start.chunk.x, start.chunk.z);
        let ships = self.ships.peek(cx, cz).unwrap_or_else(|| {
            // 先把要用的备好，再去占位置（`Cache::get` 说的）
            let (chunks, starts) = (g.bare_many(&nine(cx, cz)), self.starts_at(g, cx, cz));
            self.ships.get(cx, cz, || {
                let one = |s: &Arc<StructureStart>| match &s.coded {
                    Some(CodedPiece::Ship(piece)) => Some((s.structure.clone(), Arc::new(self.launch(g, &s.structure, s.chunk, piece, std::array::from_fn(|i| chunks[i].clone()))))),
                    _ => None,
                };
                starts.iter().filter_map(one).collect()
            })
        });
        ships.iter().find(|(id, _)| *id == start.structure).map(|(_, s)| s.clone())
    }

    /// 在起点区块为中心的九个区块上放一条沉船。照原版一个区块一遍，每一遍只放落在那个区块里的方块，再灌水、更新形状；
    /// 次序固定成先起点区块、再照远近（design.md D3）。
    fn launch(&self, g: &Gen, id: &str, c: ChunkPos, piece: &ShipPiece, chunks: [Arc<FeatureChunk>; 9]) -> Ship {
        profile::zone!("vanilla_structure_ship");
        let data = &self.loaded.data;
        let surface = |h, x: i32, z: i32| {
            let (dx, dz) = (((x >> 4) - c.x + 1).clamp(0, 2), ((z >> 4) - c.z + 1).clamp(0, 2));
            chunks[(dx + dz * 3) as usize].surface(h, x, z)
        };
        let sink = || {
            let (step, index) = data.placement_index(id).unwrap_or_default();
            let mut random = WorldgenRandom::new(0);
            let seed = random.set_decoration_seed(g.seed as i64, c.x * 16, c.z * 16);
            random.set_feature_seed(seed, index as i32, step as i32);
            random.next_int_bounded(3)
        };
        let ship = piece.blocks(data, piece.floor(data, g.height.end(), surface, sink));
        let inside = |p: BlockPos| (p.x >> 4).abs_diff(c.x) <= 1 && (p.z >> 4).abs_diff(c.z) <= 1 && g.height.contains(p.y);
        let living = ship.entities.into_iter().filter(|e| inside(e.block_pos)).collect();
        let mut out = Ship { cells: Vec::new(), data: Vec::new(), marked: Vec::new(), living };
        let mut blocks = Vec::with_capacity(ship.blocks.len());
        for b in ship.blocks.iter().filter(|b| inside(b.pos)) {
            let Some(state) = self.state(b.state) else {
                self.skip(self.block_name(b.state).to_owned());
                continue;
            };
            blocks.push(TemplateBlock { pos: b.pos, state, has_nbt: b.nbt.is_some() });
            if let Some(nbt) = &b.nbt && self.block_name(b.state) != "minecraft:jigsaw" {
                out.data.push(block_data(b.pos, nbt.clone(), holds_loot(self.block_name(b.state))));
            }
        }
        // 更新形状不看群系
        let biome = |x: i32, y: i32, z: i32| g.noise.noise_biome(x, y, z);
        let mut region = Region::new(&g.features, chunks.clone(), g.seed as i64, g.sea_level, &biome);
        let mut passes: Vec<(i32, i32)> = blocks.iter().map(|b| (b.pos.x >> 4, b.pos.z >> 4)).collect::<BTreeSet<_>>().into_iter().collect();
        passes.sort_by_key(|&(x, z)| ((x - c.x).abs().max((z - c.z).abs()), z, x));
        let originals: HashMap<_, _> = out.data.iter().map(|d| (d.pos, &d.nbt)).collect();
        let last: HashMap<_, _> = ship.loot.iter().enumerate().map(|(i, &(p, _))| (p, i)).collect();
        for at in passes {
            let here: Vec<TemplateBlock> = blocks.iter().filter(|b| (b.pos.x >> 4, b.pos.z >> 4) == at).copied().collect();
            place_blocks(&g.features, &mut region, &here);
            // 记号找实际放下的容器，模板不带 NBT 的箱子也要取种子。
            let local = |p: BlockPos| (p.x >> 4, p.z >> 4) == at && inside(p);
            for (i, &(p, table)) in ship.loot.iter().enumerate() {
                if local(p) && holds_loot(region.get_block(p).block().name()) {
                    // 重复记号都取种子，但只有最后一个需要带上原容器的数据。
                    if last[&p] != i {
                        out.marked.push(loot_chest(p, table));
                        continue;
                    }
                    let mut nbt = originals.get(&[p.x, p.y, p.z]).map(|d| (***d).clone()).unwrap_or_default();
                    nbt.insert("LootTable".into(), NbtTag::String(table.into()));
                    out.marked.push(block_data(p, Arc::new(nbt), true));
                }
            }
            for &(p, state) in &ship.final_states {
                if local(p) && let Some(state) = self.state(state) {
                    region.set_block(p, state);
                }
            }
        }
        out.cells = region.changes();
        // 和地形本来一样的格子也是船的一部分：别的结构可能先写了那里
        let changed: HashSet<BlockPos> = out.cells.iter().map(|c| c.0).collect();
        out.cells.extend(blocks.iter().filter(|b| !changed.contains(&b.pos)).map(|b| (b.pos, region.get_block(b.pos))));
        out.cells.shrink_to_fit();
        out
    }

    /// 有结构那一层的地形：改过的地形上写进结构的方块（26.3 `StructureStart.placeInChunk`）。
    /// `ships` 是 `refs` 里各个起点的沉船。
    fn build(&self, g: &Gen, cx: i32, cz: i32, refs: &[Arc<StructureStart>], ships: &[Option<Arc<Ship>>], plain: &FeatureChunk) -> Built {
        profile::zone!("vanilla_structure_place");
        let starts: Vec<&StructureStart> = refs.iter().map(|s| &**s).collect();
        let beard = Beardifier::for_structures_in_chunk(&starts, ChunkPos::new(cx, cz));
        let (min_y, height) = (g.height.min_y(), g.height.height());
        let mut chunk = if beard.affected_box().is_some() {
            FeatureChunk::from_band(&g.features, &g.band_bearded(cx, cz, &beard), min_y, height).expect("建生成器时查过每种方块都有")
        } else {
            plain.clone()
        };
        let bounds = BoundingBox::new(cx * 16, min_y + 1, cz * 16, cx * 16 + 15, min_y + height - 1, cz * 16 + 15);
        let (mut mobs, mut entities, mut jobs) = (Vec::new(), Vec::new(), Vec::<Job>::new());
        let (mut featured, mut before) = (false, None);
        for (start, ship) in refs.iter().zip(ships) {
            // 相邻区块的幽匿可能在这边放模板之前蔓延过来。保留模板写入前的地形和逐片写入次序。
            featured |= sculk::near_patch(start, cx, cz);
            let reference = start.reference_pos();
            let (step, index) = self.loaded.data.placement_index(&start.structure).unwrap_or_default();
            // 同一个结构的几个起点接着用同一个随机数
            if jobs.last().is_none_or(|j| (j.step, j.index) != (step, index)) {
                jobs.push(Job { step, index, tasks: Vec::new() });
            }
            let tasks = &mut jobs.last_mut().expect("刚放进去").tasks;
            match &start.coded {
                Some(CodedPiece::Treasure { x, z }) => {
                    featured = true;
                    tasks.push(Task::Treasure { x: *x, z: *z, after: entities.len() });
                }
                Some(CodedPiece::Ship(piece)) if piece.beached && (start.chunk.x, start.chunk.z) == (cx, cz) => tasks.push(Task::Sink),
                _ => {}
            }
            if let Some(ship) = ship {
                mobs.extend(ship.living.iter().filter(|e| bounds.contains(e.block_pos)).filter_map(|e| Mob::of(e, false)));
                let here = |p: &[i32; 3]| (p[0] >> 4, p[2] >> 4) == (cx, cz);
                let cells: Vec<(BlockPos, State)> = ship.cells.iter().filter(|c| here(&[c.0.x, c.0.y, c.0.z])).copied().collect();
                if featured && before.is_none() && !cells.is_empty() {
                    before = Some(Arc::new(chunk.clone()));
                }
                for (p, state) in &cells {
                    chunk.set(&g.features, p.x, p.y, p.z, *state);
                }
                if featured {
                    tasks.push(Task::Template(cells));
                }
                for d in ship.data.iter().chain(&ship.marked).filter(|d| here(&d.pos)) {
                    if d.loot_seed.is_some() {
                        tasks.push(Task::Container);
                    }
                    entities.push(d.clone());
                }
            }
            for piece in start.pieces.iter().filter(|p| p.bounding_box.intersects(&bounds)) {
                let parts = piece.parts(&self.loaded.data, &View { s: self, chunk: &chunk, seed: g.seed as i64 }, reference, Some(bounds));
                for part in parts {
                    match part {
                        PiecePart::Template { blocks, entities: living, waterlogging } => {
                            if featured && before.is_none() {
                                before = Some(Arc::new(chunk.clone()));
                            }
                            self.write_template(g, &mut chunk, &blocks, waterlogging);
                            if featured {
                                let known = blocks.iter().filter(|b| self.state(b.state).is_some());
                                tasks.push(Task::Template(known.map(|b| (b.pos, chunk.get(b.pos.x, b.pos.y, b.pos.z))).collect()));
                            }
                            for b in &blocks {
                                let Some(nbt) = &b.nbt else { continue };
                                let container = holds_loot(self.block_name(b.state));
                                if container {
                                    tasks.push(Task::Container);
                                }
                                entities.push(BlockData { pos: [b.pos.x, b.pos.y, b.pos.z], nbt: nbt.clone(), loot_seed: container.then_some(0) });
                            }
                            mobs.extend(living.iter().filter_map(|e| Mob::of(e, true)));
                        }
                        PiecePart::Feature { id, pos } => match g.decor.placed_feature(&id) {
                            Some(f) => {
                                featured = true;
                                tasks.push(Task::Feature(f, pos));
                            }
                            None => self.skip(format!("地物 {id}")),
                        },
                    }
                }
            }
        }
        Built { chunk: Arc::new(chunk), before, mobs, entities, jobs }
    }

    fn block_name(&self, s: structure::BlockState) -> &str {
        let blocks = self.loaded.data.blocks();
        blocks.block_name(blocks.block_of(s))
    }

    /// 一片模板的方块写进区块，`waterlogging` 时照 26.3 `StructureTemplate.placeInWorld` 灌水：原来是水源的，
    /// 能灌水的方块灌上；不是的写完以后看上、北、东、南、西有没有不是这一片写的水源，一直灌到没有变化。
    /// 别的区块里的邻居看没有结构的地形（openspec 变更 vanilla-extra-villages，design.md D4）。
    fn write_template(&self, g: &Gen, chunk: &mut FeatureChunk, blocks: &[structure::StructureBlockInfo], waterlogging: bool) {
        // 营火、蜡烛灌上水就灭（`CampfireBlock.placeLiquid`、`AbstractCandleBlock`）；没有 `lit` 的不变
        let wet = |s: State| s.with("waterlogged", "true").with("lit", "false");
        let (mut dry, mut own) = (Vec::new(), HashSet::new());
        for b in blocks {
            let p = b.pos;
            let Some(mut state) = self.state(b.state) else {
                self.skip(self.block_name(b.state).to_owned());
                continue;
            };
            if waterlogging {
                let was = chunk.get(p.x, p.y, p.z).fluid();
                if state.fluid().source {
                    own.insert(p);
                } else if takes_water(state) {
                    if was.source && was.water {
                        state = wet(state);
                    } else if !was.source {
                        dry.push(p);
                    }
                }
            }
            chunk.set(&g.features, p.x, p.y, p.z, state);
        }
        let mut filled = true;
        while filled && !dry.is_empty() {
            filled = false;
            dry.retain(|p| {
                let sides = [structure::Direction::Up, structure::Direction::North, structure::Direction::East, structure::Direction::South, structure::Direction::West];
                let near = |d| {
                    let q = p.relative(d);
                    let at = |c: &FeatureChunk| c.get(q.x, q.y, q.z).fluid();
                    (q, if [q.x >> 4, q.z >> 4] == chunk.pos() { at(chunk) } else { at(&g.bare(q.x >> 4, q.z >> 4)) })
                };
                // 头一个水源（可能是岩浆：那样不灌，也不再看）
                let Some((_, f)) = sides.into_iter().map(near).find(|(q, f)| f.source && !own.contains(q)) else { return true };
                if f.water {
                    let state = wet(chunk.get(p.x, p.y, p.z));
                    chunk.set(&g.features, p.x, p.y, p.z, state);
                }
                filled = true;
                false
            });
        }
    }

    /// 有结构那一层的地形；碰不到结构的区块就是没结构那层的。
    pub fn terrain(&self, g: &Gen, cx: i32, cz: i32) -> Arc<FeatureChunk> {
        self.built(g, cx, cz).map_or_else(|| g.bare(cx, cz), |b| b.chunk.clone())
    }

    /// 有结构那一层的改动清单；周围一圈都碰不到结构的就是没结构那层的（不要地物的世界是没有）。
    fn list(&self, g: &Gen, cx: i32, cz: i32) -> Option<Arc<Lists>> {
        if !self.near(g, cx, cz, 1) {
            return g.decorate.then(|| g.decor.list_at(g, cx, cz));
        }
        if let Some(l) = self.lists.peek(cx, cz) {
            return Some(l);
        }
        let mut chunks = nine(cx, cz).map(|(x, z)| self.terrain(g, x, z));
        let _ready = g.chunk_biomes_many(&nine(cx, cz));
        let built = self.built(g, cx, cz);
        let patches = self.patches(g, cx, cz);
        let patch = patches.as_ref().and_then(|p| p.chunk(cx, cz));
        // 只有城市一个任务才可预置城市模板。宝藏等更早的任务必须先看到模板写入前的地形。
        if let Some(b) = &built
            && !patch.is_some_and(|p| matches!(b.jobs.as_slice(), [j] if (j.step, j.index) == p.job))
            && let Some(before) = b.before.clone()
        {
            chunks[4] = before;
        }
        Some(self.lists.get(cx, cz, || g.decor.list_on(g, cx, cz, chunks, built.as_ref().map_or(&[], |b| &b.jobs), patch)))
    }

    /// 这个区块里方块实体的数据，容器的种子取好了的。同一格写了几次的只留最后一次。
    fn entities(&self, g: &Gen, cx: i32, cz: i32, built: &Built) -> Vec<BlockData> {
        let treasure = |j: &Job| j.tasks.iter().any(|t| matches!(t, Task::Treasure { .. }));
        if built.entities.is_empty() && !built.jobs.iter().any(treasure) {
            return Vec::new();
        }
        let list = self.list(g, cx, cz).expect("碰到结构的区块都有清单");
        let mut seeds = list.loot.iter().copied();
        let mut all: Vec<BlockData> = built.entities.clone();
        for s in all.iter_mut().filter_map(|d| d.loot_seed.as_mut()) {
            *s = seeds.next().expect("一个容器一个种子");
        }
        // 倒着插入，不移动更早的下标。后续模板盖住宝藏时以模板为准。
        for &(after, p, seed) in list.chests.iter().rev() {
            all.insert(after, BlockData { loot_seed: Some(seed), ..loot_chest(BlockPos::new(p.x, p.y, p.z), TREASURE_LOOT) });
        }
        let last: HashMap<[i32; 3], usize> = all.iter().enumerate().map(|(i, d)| (d.pos, i)).collect();
        all.into_iter().enumerate().filter(|(i, d)| last[&d.pos] == *i).map(|(_, d)| d).collect()
    }

    /// 同 [`super::decor::Decor::writes`]，用有结构那一层的清单。
    pub fn writes(&self, g: &Gen, c: (i32, i32), grown: impl Fn(i32, i32) -> bool) -> Vec<Write> {
        column_writes(c, &|x, z| if grown(x, z) { self.list(g, x, z) } else { None })
    }

    /// 这一列生成的时候有没有放结构 `id` 的结构集；还没生成过的算有。没有的，算得出起点，列里也没有它。
    fn had(&self, g: &Gen, id: &str, c: (i32, i32)) -> bool {
        let had = |set: &crate::generated::Set| self.loaded.data.sets_placing(id).iter().any(|p| set.iter().any(|n| n.strip_prefix(super::STRUCTURE_SET) == Some(*p)));
        g.past.set_of(c).is_none_or(had)
    }

    /// 碰到这个区块、会换掉生成名单的结构（26.3 `StructureManager.getAllStructuresAt` 里写了 `spawn_overrides` 的）。
    pub fn spawn_boxes(&self, g: &Gen, cx: i32, cz: i32) -> Vec<SpawnBox> {
        if self.loaded.overrides.is_empty() {
            return Vec::new();
        }
        let corners = |b: &BoundingBox| [[b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z]];
        let one = |s: &Arc<StructureStart>| {
            let overrides = self.loaded.overrides.get(&s.structure).filter(|_| self.had(g, &s.structure, (cx, cz)))?.clone();
            Some(SpawnBox { overrides, bounds: corners(&s.bounding_box), pieces: s.pieces.iter().map(|p| corners(&p.bounding_box)).chain(s.coded.iter().map(|_| corners(&s.bounding_box))).collect() })
        };
        self.refs(g, cx, cz).iter().filter_map(one).collect()
    }

    /// 包围盒包住 `pos` 的、`wanted` 里的结构：(结构 id, 起点区块)。照 26.3 `StructureManager.getStructureAt`。
    pub fn at(&self, g: &Gen, wanted: &[&str], pos: BlockPos) -> Option<(String, (i32, i32))> {
        let refs = self.refs(g, pos.x >> 4, pos.z >> 4);
        let s = refs.iter().find(|s| wanted.contains(&&*s.structure) && s.bounding_box.contains(pos) && self.had(g, &s.structure, (s.chunk.x, s.chunk.z)))?;
        Some((s.structure.to_string(), (s.chunk.x, s.chunk.z)))
    }

    /// 离 `from` 最近的、`wanted` 里的、`claim(结构 id, 起点区块)` 认得下的结构；碰到一座问一次。照 26.3 `ChunkGenerator.findNearestMapStructure`：
    /// 同心环的逐个比；随机分布的从里往外一圈一圈找（一圈是 `spacing` 个区块，只走边），哪一圈找到了就停，最多 `radius` 圈。
    pub fn locate(&self, g: &Gen, wanted: &[&str], from: BlockPos, radius: i32, claim: &dyn Fn(&str, (i32, i32)) -> bool) -> Option<FoundStructure> {
        let data = &self.loaded.data;
        // 选址方式（一个结构集一个）→ 要找的结构，都照碰到的先后
        let mut scans: Vec<(&str, Vec<&str>)> = Vec::new();
        for &w in wanted {
            for set in data.sets_placing(w).into_iter().filter(|s| self.loaded.sets.iter().any(|e| e == s)) {
                let i = scans.iter().position(|(s, _)| *s == set).unwrap_or_else(|| {
                    scans.push((set, Vec::new()));
                    scans.len() - 1
                });
                if !scans[i].1.contains(&w) {
                    scans[i].1.push(w);
                }
            }
        }
        let land = Land(g);
        let state = self.state_for(&land, g);
        let dist = |p: BlockPos| {
            let (x, y, z) = ((p.x - from.x) as f64, (p.y - from.y) as f64, (p.z - from.z) as f64);
            x * x + y * y + z * z
        };
        // `getStructureGeneratingAt`
        let at = |set: &str, ids: &[&str], c: ChunkPos| {
            // 频率、排斥区先挡掉大多数候选区块。别的集也可能在这里放同一个结构，所以要找的集都问
            if !scans.iter().any(|(s, _)| state.is_structure_chunk(s, c)) {
                return None;
            }
            let here = match self.regions.peek(c.x >> REGION, c.z >> REGION) {
                Some(region) => region.iter().filter(|s| s.chunk == c).map(|s| s.structure.clone()).collect(),
                None => self.ids(&state, c),
            };
            let found = ids.iter().find(|id| here.iter().any(|h| **h == ***id) && self.had(g, id, (c.x, c.z)) && claim(id, (c.x, c.z)))?;
            Some((found.to_string(), c, data.structure_set(set)?.placement.locate_pos(c)))
        };
        type Found = (String, ChunkPos, BlockPos);
        let mut nearest: Option<(f64, Found)> = None;
        let mut closer = |found: Found| {
            let d = dist(found.2);
            if nearest.as_ref().is_none_or(|n| d < n.0) {
                nearest = Some((d, found));
            }
        };
        let mut spread = Vec::new();
        for (set, ids) in &scans {
            match &data.structure_set(set)?.placement {
                StructurePlacement::ConcentricRings { .. } => {
                    let mut best: Option<(f64, Found)> = None;
                    for &c in state.ring_positions(set).unwrap_or(&[]) {
                        let d = dist(BlockPos::new(c.x * 16 + 8, 32, c.z * 16 + 8));
                        if best.as_ref().is_none_or(|b| d < b.0)
                            && let Some(found) = at(set, ids, c)
                        {
                            best = Some((d, found));
                        }
                    }
                    if let Some((_, found)) = best {
                        closer(found);
                    }
                }
                StructurePlacement::RandomSpread { spacing, .. } => spread.push((*set, ids, *spacing)),
                StructurePlacement::DimensionOrigin => {}
            }
        }
        let origin = ChunkPos::new(from.x >> 4, from.z >> 4);
        for r in 0..=radius {
            let mut any = false;
            for &(set, ids, spacing) in &spread {
                // `getNearestGeneratedStructure`：这一圈上第一个有结构的格子
                let ring = (-r..=r).flat_map(|x| (-r..=r).map(move |z| (x, z))).filter(|(x, z)| x.abs() == r || z.abs() == r);
                let found = ring.filter_map(|(x, z)| at(set, ids, state.potential_structure_chunk(set, ChunkPos::new(origin.x + spacing * x, origin.z + spacing * z))?)).next();
                if let Some(found) = found {
                    any = true;
                    closer(found);
                }
            }
            if any {
                break;
            }
        }
        nearest.map(|(_, (id, c, p))| FoundStructure { id, chunk: (c.x, c.z), pos: [p.x, p.y, p.z] })
    }

    /// 片的各部分 → 要放的方块和实体（`/place` 用）。引擎没有的方块、地物片都不放，计数。
    fn collect(&self, g: &Gen, parts: Vec<PiecePart>, out: &mut Placed) {
        for part in parts {
            match part {
                PiecePart::Template { blocks, entities, .. } => self.collect_template(g, blocks, &entities, true, out),
                PiecePart::Feature { id, .. } => self.skip(format!("地物 {id}")),
            }
        }
    }

    fn collect_template(&self, g: &Gen, blocks: Vec<structure::StructureBlockInfo>, entities: &[structure::StructureEntityInfo], finalize: bool, out: &mut Placed) {
        for b in blocks {
            let pos = [b.pos.x, b.pos.y, b.pos.z];
            match self.state(b.state) {
                Some(state) if g.height.contains(b.pos.y) => {
                    out.blocks.push((pos, g.decor.block(state)));
                    if let Some(nbt) = b.nbt {
                        out.entities.push(BlockData { pos, nbt, loot_seed: holds_loot(self.block_name(b.state)).then_some(0) });
                    }
                }
                Some(_) => {}
                None => self.skip(self.block_name(b.state).to_owned()),
            }
        }
        out.mobs.extend(entities.iter().filter_map(|e| Mob::of(e, finalize)));
    }

    fn placed(b: &BoundingBox) -> Placed {
        Placed { min: [b.min.x, b.min.y, b.min.z], max: [b.max.x, b.max.y, b.max.z], blocks: Vec::new(), mobs: Vec::new(), entities: Vec::new() }
    }

    /// `/place structure`（26.3 `PlaceCommand.placeStructure`）：在 `pos` 所在的区块照世界生成的办法拼一个，不查群系，
    /// 再照 `placeInChunk` 逐个区块取方块。地形不改（原版也不改）。拼不出来的给 `None`。
    pub fn place_structure(&self, g: &Gen, id: &str, pos: BlockPos) -> Option<Placed> {
        let data = &self.loaded.data;
        let land = Land(g);
        let start = data.kind(id)?.generate(data, &land, g.seed as i64, ChunkPos::new(pos.x >> 4, pos.z >> 4), &|_| true)?;
        let (b, view, reference) = (start.bounding_box, Whole { s: self, g }, start.reference_pos());
        let mut out = Self::placed(&b);
        if let Some(piece) = &start.coded {
            // 沉船只在起点周围九个区块内写入，命令检查加载范围也只看这些区块。
            for (i, c) in [(0, start.chunk.x), (2, start.chunk.z)] {
                out.min[i] = out.min[i].max(c * 16 - 16);
                out.max[i] = out.max[i].min(c * 16 + 31);
            }
            self.place_coded(g, id, start.chunk, piece, &mut out);
            return Some(out);
        }
        let (low, high) = (g.height.min_y(), g.height.min_y() + g.height.height());
        for cz in b.min.z >> 4..=b.max.z >> 4 {
            for cx in b.min.x >> 4..=b.max.x >> 4 {
                let bounds = BoundingBox::new(cx * 16, low, cz * 16, cx * 16 + 15, high, cz * 16 + 15);
                for piece in start.pieces.iter().filter(|p| p.bounding_box.intersects(&bounds)) {
                    self.collect(g, piece.parts(data, &view, reference, Some(bounds)), &mut out);
                }
            }
        }
        Some(out)
    }

    /// 命令放写死的结构：和生成时同一段代码，放在生成出来的地形上。
    fn place_coded(&self, g: &Gen, id: &str, c: ChunkPos, piece: &CodedPiece, out: &mut Placed) {
        let chunks = nine(c.x, c.z).map(|(x, z)| self.terrain(g, x, z));
        let cells = match piece {
            CodedPiece::Ship(piece) => {
                let ship = self.launch(g, id, c, piece, chunks);
                out.mobs.extend(ship.living.iter().filter_map(|e| Mob::of(e, false)));
                // PlaceCommand 按 z、x 遍历区块。每个区块先放模板再处理记号，稳定排序保留各自的次序。
                out.entities.extend(ship.data.into_iter().chain(ship.marked));
                out.entities.sort_by_key(|d| (d.pos[2] >> 4, d.pos[0] >> 4));
                ship.cells
            }
            &CodedPiece::Treasure { x, z } => {
                let biome = |x: i32, y: i32, z: i32| g.noise.noise_biome(x, y, z);
                let mut region = Region::new(&g.features, chunks, g.seed as i64, g.sea_level, &biome);
                let chest = place_treasure(&g.features, &mut region, &mut WorldgenRandom::new(0), x, z);
                out.entities.extend(chest.map(|(p, _)| loot_chest(p, TREASURE_LOOT)));
                region.changes()
            }
        };
        out.blocks.extend(cells.iter().map(|(p, s)| ([p.x, p.y, p.z], g.decor.block(*s))));
    }

    /// `/place jigsaw`（26.3`JigsawPlacement.generateJigsaw`）。
    pub fn place_jigsaw(&self, g: &Gen, pool: &str, target: &str, max_depth: i32, pos: BlockPos) -> Option<Placed> {
        let data = &self.loaded.data;
        let land = Land(g);
        let start = structure::generate_jigsaw(data, &land, g.seed as i64, pool, target, max_depth, pos)?;
        let mut out = Self::placed(&start.bounding_box);
        for piece in &start.pieces {
            self.collect(g, piece.parts(data, &Whole { s: self, g }, pos, None), &mut out);
        }
        Some(out)
    }

    /// `/place template`（26.3 `PlaceCommand.placeTemplate`）。`rotation` 是顺时针转几个 90°。模板不存在、放不了的给 `None`。
    /// 给的范围是原版查加载用的那个：`pos` 到 `pos` 加上没转的尺寸。
    #[allow(clippy::too_many_arguments)]
    pub fn place_template(&self, g: &Gen, id: &str, pos: BlockPos, mirror: u8, rotation: u8, integrity: f32, seed: i64) -> Option<Placed> {
        let data = &self.loaded.data;
        let mirror = [structure::Mirror::None, structure::Mirror::LeftRight, structure::Mirror::FrontBack][mirror.min(2) as usize];
        let rotation = [structure::Rotation::None, structure::Rotation::Clockwise90, structure::Rotation::Clockwise180, structure::Rotation::Counterclockwise90][rotation as usize & 3];
        let (x, y, z) = structure::template_size(data, id, structure::Rotation::None)?;
        let t = structure::place_template_mirrored(data, id, pos, mirror, rotation, integrity, seed).filter(|t| t.placed)?;
        let mut out = Self::placed(&BoundingBox::from_corners(pos, pos.offset(x, y, z)));
        self.collect_template(g, t.blocks, &t.entities, false, &mut out);
        // 战利品的种子也取自命令给的种子（`StructureBlockEntity.createRandom`）
        let mut random = levelgen::RandomSource::legacy(seed);
        out.entities.iter_mut().filter_map(|d| d.loot_seed.as_mut()).for_each(|s| *s = random.next_long());
        Some(out)
    }

    /// 这一列有结构和没结构差在哪（design.md D1、D2）。没有差别的给 `None`。
    pub fn baked(&self, g: &Gen, cx: i32, cz: i32) -> Option<Baked> {
        // 一列写的是周围一圈的清单（该不该整棵不写要再看一圈），一张清单看的是周围一圈的地形
        if !self.near(g, cx, cz, 3) {
            return None;
        }
        profile::zone!("vanilla_structure_diff");
        let (with, without) = (g.decorated_on(cx, cz, 0, Some(self)), g.decorated_on(cx, cz, 0, None));
        let mut blocks: Vec<(u32, BlockId)> = Vec::new();
        for (i, (a, b)) in with.sections.iter().zip(&without.sections).enumerate() {
            let same = match (a, b) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            if same {
                continue;
            }
            let y0 = g.height.section_y(i) * 16;
            let at = |s: &Option<crate::SectionBlocks>, k: usize| s.as_ref().map_or(AIR, |s| s[k]);
            blocks.extend((0..4096usize).filter(|&k| at(a, k) != at(b, k)).map(|k| (cell((k & 15) as i32, y0 + (k >> 8) as i32, (k >> 4 & 15) as i32), at(a, k))));
        }
        let built = self.built(g, cx, cz);
        let mobs = built.as_ref().map(|b| b.mobs.clone()).unwrap_or_default();
        let entities = built.map(|b| self.entities(g, cx, cz, &b)).unwrap_or_default();
        (!blocks.is_empty() || !mobs.is_empty()).then_some(Baked { blocks, mobs, entities })
    }
}
