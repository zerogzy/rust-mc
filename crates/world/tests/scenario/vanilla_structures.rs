//! 场景测试：数据包里的拼图式结构接进原版世界生成（openspec 变更 terrain-structures，specs/vanilla-structures/spec.md）。
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! - 测试数据包在 `tests/data/structures-pack/`（每个场景用哪份数据见里面的 `说明.md`），种子 12345。
//! - 对照是测试自己用 `structure` 算的起点（[`direct`]）和每一片的方块（[`expected`]），地形高度、群系直接问 `levelgen`（[`Land`]）。
//! - "游戏里第一次生成的列" = 没结构的列（`column`）套上差别（`structures`），见 [`World`]。
//! - 各个结构集的候选区块都挤在同一片 12×12 个区块里，起点周围常有别的结构：起点按场景要的条件挑（[`clear`]、[`quiet`]），
//!   挑不到就失败；比地形时别的结构的片、别的结构改的地形都算进去。
//! - 要本机的官方 26.3 jar，没有就失败。「去过的地方不变」「结构里的生物」、命令和视图不在这里。

use levelgen::{MultiNoiseBiomeSource, SamplerContext, WorldgenData};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use structure::{Beardifier, BlockPos, BoundingBox, ChunkGeneratorStructureState, ChunkPos, Heightmap, PiecePart, StructureData, StructureStart, TerrainAdjustment};
use world::generated::Generated;
use world::generator::{Baked, GeneratorContext, Registry};
use world::height::{cell, uncell};
use world::log::Capture;
use world::terrain_gen::Terrain;
use world::vanilla::block_for;
use world::{AIR, BlockId, Column, reg};

type At = (i32, i32);
type P = (i32, i32, i32);

const SEED: i64 = 12345;
const MIN_Y: i32 = -64;
const MAX_Y: i32 = 319;
/// 读进测试数据包以后启用的结构集，注册表次序。
const TEN: [&str; 10] = ["ws:box", "ws:bury", "ws:capsule", "ws:desert_only", "ws:mixed", "ws:odd", "ws:plain", "ws:thin", "ws:twice_a", "ws:twice_b"];

// ---------------- 数据和生成器 ----------------

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

fn pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/structures-pack")
}

/// 游戏按预设 `minecraft:normal` 建的地形。`features` 是 false 就不放地物（装饰之前的地形）。
fn build(features: bool, packs: &[PathBuf]) -> Terrain {
    let packs = &packs.iter().cloned().map(world::PackAt::Path).collect::<Vec<_>>();
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let mut stem = p.overworld.clone();
    if !features {
        stem.settings["features"] = json!(false);
    }
    let settings = stem.settings.clone();
    let generated = Generated::default();
    let ctx =
        GeneratorContext { seed: SEED, settings: &settings, dimension: &p.overworld.dimension, jar: Some(&JAR), bare: &[], generated: &generated, table: None, biome_tags: &r.biome_tags, packs };
    r.create(p.id, stem, &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

/// 带测试数据包的：不放地物的，和放地物的（默认设置）。
static BARE: LazyLock<Terrain> = LazyLock::new(|| build(false, &[pack()]));
static FULL: LazyLock<Terrain> = LazyLock::new(|| build(true, &[pack()]));

/// 对照的地形：直接用 `levelgen`，底层取法；后一个是海平面。
static DIRECT: LazyLock<(levelgen::ChunkGenerator, i32)> = LazyLock::new(|| {
    let data = WorldgenData::open(&JAR).unwrap();
    let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
    let sea = settings.sea_level;
    (levelgen::ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), SEED).unwrap(), sea)
});

/// 对照的拼接看到的地形：高度是没有结构的地面，群系是四分之一格的。
struct Land;
static LAND: Land = Land;

impl structure::Terrain for Land {
    fn first_free_height(&self, x: i32, z: i32, heightmap: Heightmap) -> i32 {
        let (floor, surface) = DIRECT.0.base_heights(&mut SamplerContext::cached(), x, z);
        if matches!(heightmap, Heightmap::OceanFloorWg | Heightmap::OceanFloor) { floor } else { surface }
    }
    fn min_y(&self) -> i32 {
        MIN_Y
    }
    fn height(&self) -> i32 {
        MAX_Y - MIN_Y + 1
    }
    fn sea_level(&self) -> i32 {
        DIRECT.1
    }
    fn biome(&self, quart_x: i32, quart_y: i32, quart_z: i32) -> &str {
        DIRECT.0.noise_biome(quart_x, quart_y, quart_z).name()
    }
}

/// 对照算方块时处理器读的世界：全是空气（这个包的池没有读世界的处理器）。
impl structure::WorldView for Land {
    fn block(&self, _: BlockPos) -> structure::BlockState {
        structure::BlockTable::vanilla().air()
    }
    fn height(&self, _: Heightmap, _: i32, _: i32) -> i32 {
        0
    }
    fn seed(&self) -> i64 {
        SEED
    }
}

/// `rmc-test-` 开头的临时目录，丢掉时删。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp(name: &str) -> Temp {
    let dir = Temp(std::env::temp_dir().join(format!("rmc-test-structures-{name}-{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).unwrap();
    dir
}

/// 不含结构集的数据包：只有 `pack.mcmeta` 和空的 `data/`。
fn empty_pack(name: &str) -> Temp {
    let t = temp(name);
    std::fs::write(t.0.join("pack.mcmeta"), r#"{"pack":{"description":"rmc-test 空包","pack_format":90}}"#).unwrap();
    std::fs::create_dir_all(t.0.join("data")).unwrap();
    t
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), &target).unwrap();
        }
    }
}

/// 八个线程分着算，结果的次序同 `list`。
fn spread<T: Sync, R: Send>(list: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let f = &f;
    std::thread::scope(|s| {
        let threads: Vec<_> = list.chunks(list.len().div_ceil(8).max(1)).map(|part| s.spawn(move || part.iter().map(f).collect::<Vec<R>>())).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

/// 一片正方形的区块，先 z 后 x。
fn area(r: Range<i32>) -> impl Iterator<Item = At> {
    let rows = r.clone();
    rows.flat_map(move |z| r.clone().map(move |x| (x, z)))
}

/// 包围盒盖到的区块，往外多带 `more` 圈。
fn chunks_of(b: &BoundingBox, more: i32) -> Vec<At> {
    let (x0, x1, z0, z1) = ((b.min.x >> 4) - more, (b.max.x >> 4) + more, (b.min.z >> 4) - more, (b.max.z >> 4) + more);
    (z0..=z1).flat_map(|z| (x0..=x1).map(move |x| (x, z))).collect()
}

fn cells_of(b: &BoundingBox) -> impl Iterator<Item = P> {
    let b = *b;
    (b.min.y..=b.max.y).flat_map(move |y| (b.min.z..=b.max.z).flat_map(move |z| (b.min.x..=b.max.x).map(move |x| (x, y, z))))
}

fn ident(id: BlockId) -> &'static str {
    reg().block_ident(id).as_str()
}

/// 一列里这些高度上有多少树叶。
fn leaves(col: &Column, ys: Range<i32>) -> usize {
    ys.map(|y| (0..256usize).filter(|i| reg().tag(col.get(i % 16, y, i / 16), "minecraft:leaves")).count()).sum()
}

fn assert_same(a: &Column, b: &Column, what: &str) {
    for (y, i) in (MIN_Y..=MAX_Y).flat_map(|y| (0..256usize).map(move |i| (y, i))) {
        let (p, q) = (a.get(i % 16, y, i / 16), b.get(i % 16, y, i / 16));
        assert!(p == q, "{what}：({}, {y}, {}) 一边是 {}，一边是 {}", i % 16, i / 16, world::name_of(p), world::name_of(q));
    }
}

/// 结构的方块状态所属方块的名字。
fn name(data: &StructureData, s: structure::BlockState) -> &str {
    data.blocks().block_name(data.blocks().block_of(s))
}

/// 结构的方块状态在引擎里是哪个方块；引擎没有这种方块的是 None。
fn engine(data: &StructureData, s: structure::BlockState) -> Option<BlockId> {
    reg().default_of(name(data, s)).map(|_| block_for(&data.blocks().text(s)))
}

/// 游戏里第一次生成的列：每个区块是没结构的列，和它套上的差别。
struct World(HashMap<At, (Arc<Column>, HashMap<u32, BlockId>)>);

impl World {
    fn make(t: &Terrain, chunks: &[At]) -> Self {
        let made = spread(chunks, |&(cx, cz)| {
            let col = t.column(cx, cz, 0).expect("原版地形不用等数据");
            let diff: HashMap<u32, BlockId> = t.structures(cx, cz).map(|b| b.blocks.into_iter().collect()).unwrap_or_default();
            (col, diff)
        });
        World(chunks.iter().copied().zip(made).collect())
    }

    fn col(&self, x: i32, z: i32) -> &(Arc<Column>, HashMap<u32, BlockId>) {
        self.0.get(&(x >> 4, z >> 4)).unwrap_or_else(|| panic!("测试没生成 ({x}, {z}) 所在的列"))
    }

    /// 有结构时的方块，世界坐标。
    fn get(&self, x: i32, y: i32, z: i32) -> BlockId {
        let (col, diff) = self.col(x, z);
        diff.get(&cell(x, y, z)).copied().unwrap_or_else(|| col.get((x & 15) as usize, y, (z & 15) as usize))
    }

    /// 全部有结构和没结构不一样的格子，世界坐标。
    fn diffs(&self) -> impl Iterator<Item = P> + '_ {
        let world = |cx: i32, cz: i32, (x, y, z): (usize, i32, usize)| (cx * 16 + x as i32, y, cz * 16 + z as i32);
        self.0.iter().flat_map(move |(&(cx, cz), (_, diff))| diff.keys().map(move |&k| world(cx, cz, uncell(k))))
    }

    /// 没结构的列里，这些高度上有多少树叶。
    fn leaves(&self, ys: Range<i32>) -> usize {
        self.0.values().map(|(col, _)| leaves(col, ys.clone())).sum()
    }
}

/// 起点的要紧处：结构 id、起点区块、每一片的包围盒，最后是整个的包围盒。
type Sig = (String, At, Vec<BoundingBox>);

fn sig(s: &StructureStart) -> Sig {
    (s.structure.to_string(), (s.chunk.x, s.chunk.z), s.pieces.iter().map(|p| p.bounding_box).chain([s.bounding_box]).collect())
}

fn sigs(t: &Terrain, (cx, cz): At) -> Vec<Sig> {
    t.structure_starts(cx, cz).iter().map(|s| sig(s)).collect()
}

fn starts_in(t: &Terrain, r: Range<i32>) -> Vec<Arc<StructureStart>> {
    let rows: Vec<i32> = r.clone().collect();
    spread(&rows, |&z| r.clone().flat_map(|x| t.structure_starts(x, z)).collect::<Vec<_>>()).into_iter().flatten().collect()
}

/// 区块 −16..80 里的全部起点：0..64 那一片和它周围够得着它的。
static WIDE: LazyLock<Vec<Arc<StructureStart>>> = LazyLock::new(|| starts_in(&BARE, -16..80));
/// 0..64 里挑不到要的起点时用的大一圈的范围。
static BIG: LazyLock<Vec<Arc<StructureStart>>> = LazyLock::new(|| starts_in(&BARE, -160..224));

/// 起点的清单，和从里面挑起点时起点区块要在的范围（留出边，够得着它的起点都在清单里）。
fn pool(big: bool) -> (&'static [Arc<StructureStart>], Range<i32>) {
    if big { (&BIG[..], -144..208) } else { (&WIDE[..], 0..64) }
}

fn same(a: &StructureStart, b: &StructureStart) -> bool {
    a.structure == b.structure && a.chunk == b.chunk
}

/// 两个结构有片相交。
fn touch(a: &StructureStart, b: &StructureStart) -> bool {
    a.pieces.iter().any(|p| b.pieces.iter().any(|q| p.bounding_box.intersects(&q.bounding_box)))
}

/// 别的结构的片都不和它的片相交。
fn clear(list: &[Arc<StructureStart>], s: &StructureStart) -> bool {
    list.iter().all(|o| same(o, s) || !touch(o, s))
}

/// 别的改地形的结构都离它远（它们的包围盒已经扩过 12 格，再留两个区块）。
fn quiet(list: &[Arc<StructureStart>], s: &StructureStart) -> bool {
    list.iter().all(|o| same(o, s) || o.terrain_adaptation == TerrainAdjustment::None || !o.bounding_box.inflated_by(32).intersects(&s.bounding_box))
}

/// 这一格在某个结构的某一片的包围盒里。
fn in_piece(list: &[Arc<StructureStart>], (x, y, z): P) -> bool {
    list.iter().any(|s| s.pieces.iter().any(|p| p.bounding_box.contains(BlockPos::new(x, y, z))))
}

/// 区块 0..64 里第一个合条件的 `structure` 起点；没有就失败。
fn pick(structure: &str, ok: impl Fn(&StructureStart) -> bool) -> Arc<StructureStart> {
    let fits = |s: &&Arc<StructureStart>| &*s.structure == structure && (0..64).contains(&s.chunk.x) && (0..64).contains(&s.chunk.z) && ok(&***s);
    WIDE.iter().find(fits).cloned().unwrap_or_else(|| panic!("前提不成立：区块 0..64 里没有合条件的 {structure} 起点（换种子或放大范围）"))
}

/// 同一个起点在另一个生成器里的那一份。
fn own(t: &Terrain, s: &StructureStart) -> Arc<StructureStart> {
    t.structure_starts(s.chunk.x, s.chunk.z).into_iter().find(|o| same(o, s)).expect("同样的种子和包，起点应当一样")
}

/// 直接用 `structure` 算一个区块的起点：结构集按次序，集里的结构在这个区块已经有起点的跳过整个集。
fn direct(data: &StructureData, state: &ChunkGeneratorStructureState, sets: &[String], (cx, cz): At) -> Vec<Sig> {
    let mut out: Vec<StructureStart> = Vec::new();
    for set in sets {
        let members = &data.structure_set(set).expect("启用的结构集都在结构数据里").structures;
        if out.iter().any(|s| members.iter().any(|(m, _)| *m == s.structure)) {
            continue;
        }
        if let Some((_, start)) = state.create_structure(set, ChunkPos::new(cx, cz)) {
            out.push(start);
        }
    }
    out.iter().map(sig).collect()
}

/// 直接用 `structure` 算一个起点每一格最后写的方块：按片的先后，后写的盖先写的。
fn expected(data: &StructureData, s: &StructureStart) -> BTreeMap<P, structure::BlockState> {
    let mut out = BTreeMap::new();
    for part in s.pieces.iter().flat_map(|piece| piece.parts(data, &LAND, s.reference_pos(), None)) {
        if let PiecePart::Template { blocks, .. } = part {
            out.extend(blocks.iter().map(|b| ((b.pos.x, b.pos.y, b.pos.z), b.state)));
        }
    }
    out
}

fn data_of(t: &Terrain) -> &StructureData {
    t.structure_data().expect("带测试数据包的生成器应当有结构数据")
}

// ---------------- 场景 ----------------

// vanilla-structures / 读数据包和模组 jar 里的结构 / 数据包的结构集启用，官方的不启用
#[test]
fn pack_sets_enabled_official_not() {
    let sets = BARE.structure_sets();
    assert_eq!(sets, TEN, "启用的结构集要正好是数据包里的十个，照注册表次序");
    assert!(!sets.iter().any(|s| s == "minecraft:villages"), "官方的结构集不该启用");
    let data = data_of(&BARE);
    assert!(data.structure_set("minecraft:villages").is_some(), "前提：官方的结构集读进来了，只是没启用");
    assert!(data.pool("minecraft:empty").is_some(), "数据包引用的官方模板池 minecraft:empty 要读得到");
    let pools = ["ws:hut", "ws:hut/annex", "ws:wide", "ws:odd"];
    assert!(pools.iter().all(|p| data.pool(p).is_some()), "数据包的四个模板池要都读得进来（它们的后备池是官方的 minecraft:empty）");
}

// vanilla-structures / 读数据包和模组 jar 里的结构 / 坏文件不挡住世界
#[test]
fn broken_file_does_not_block_world() {
    // 同一组路径的结构数据一个进程只读一次、一样的警告只写一次：复制一份路径不同的包，警告才会再写
    let tmp = temp("broken");
    copy_dir(&pack(), &tmp.0);
    let tag = tmp.0.file_name().unwrap().to_string_lossy().into_owned();
    let log = Capture::start();
    let t = build(false, &[tmp.0.clone()]);
    let lines = log.lines();
    let mine = |what: &str| lines.iter().any(|l| l.contains(&tag) && l.contains(what));
    assert!(mine("worldgen/structure/broken.json"), "警告里要有坏文件的名字 worldgen/structure/broken.json，收到的是 {lines:?}");
    assert!(mine("结构集 ws:broken"), "引用坏结构的结构集 ws:broken 要有一条警告，收到的是 {lines:?}");
    let sets = t.structure_sets();
    assert!(!sets.iter().any(|s| s == "ws:broken"), "引用坏结构的结构集不该启用");
    assert_eq!(sets, TEN, "别的结构集照常启用");
}

fn assert_no_structures(t: &Terrain, what: &str) {
    assert!(t.structure_data().is_none(), "{what}：不该读结构数据");
    assert!(t.structure_sets().is_empty(), "{what}：不该有启用的结构集");
    for (cx, cz) in [(0, 0), (5, -3), (30, 30), (-40, 17), (100, 100)] {
        assert!(t.structures(cx, cz).is_none(), "{what}：区块 ({cx}, {cz}) 不该有结构的差别");
        assert!(t.structure_starts(cx, cz).is_empty(), "{what}：区块 ({cx}, {cz}) 不该有起点");
    }
}

// vanilla-structures / 读数据包和模组 jar 里的结构 / 没有包时不读
#[test]
fn no_packs_no_structure_data() {
    assert_no_structures(&build(true, &[]), "没有包");
    let tmp = empty_pack("nosets");
    assert_no_structures(&build(true, &[tmp.0.clone()]), "只有一个不含结构集的包");
}

// vanilla-structures / 结构起点照原版算 / 起点和直接拼出来的一致
#[test]
fn starts_match_direct() {
    let data = data_of(&BARE);
    let state = ChunkGeneratorStructureState::new(data, &LAND, SEED);
    let sets = BARE.structure_sets();
    let chunks: Vec<At> = area(0..64).collect();
    let game = spread(&chunks, |&c| sigs(&BARE, c));
    let alone = spread(&chunks, |&c| direct(data, &state, &sets, c));
    let total: usize = alone.iter().map(Vec::len).sum();
    assert!(total >= 5, "前提：直接算，这一片里的起点不少于 5 个，实际 {total} 个");
    for ((c, a), b) in chunks.iter().zip(&game).zip(&alone) {
        assert!(a == b, "区块 {c:?} 的起点不一样：\n游戏 {a:?}\n直接算 {b:?}");
    }
}

// vanilla-structures / 结构起点照原版算 / 同一个结构不放两次
#[test]
fn same_structure_not_placed_twice() {
    let state = ChunkGeneratorStructureState::new(data_of(&BARE), &LAND, SEED);
    let sets = BARE.structure_sets();
    let at = |name: &str| sets.iter().position(|s| s == name).unwrap_or_else(|| panic!("前提：结构集 {name} 要启用"));
    assert!(at("ws:twice_a") < at("ws:twice_b"), "前提：ws:twice_a 的注册表次序在 ws:twice_b 前面");
    let mut chosen = 0;
    for (cx, cz) in area(0..64) {
        let c = ChunkPos::new(cx, cz);
        let (a, b) = (state.is_structure_chunk("ws:twice_a", c), state.is_structure_chunk("ws:twice_b", c));
        assert_eq!(a, b, "前提：两个结构集的选址相同，区块 ({cx}, {cz}) 却不一样");
        let n = BARE.structure_starts(cx, cz).iter().filter(|s| &*s.structure == "ws:twice").count();
        assert_eq!(n, a as usize, "区块 ({cx}, {cz})：两个结构集都选中它时，ws:twice 的起点只该有一个；没选中时没有");
        chosen += a as usize;
    }
    assert!(chosen >= 3, "前提：这一片里两个结构集都选中的区块不少于 3 个，实际 {chosen} 个");
}

// vanilla-structures / 结构起点照原版算 / 群系不对的没有起点
#[test]
fn wrong_biome_has_no_start() {
    let state = ChunkGeneratorStructureState::new(data_of(&BARE), &LAND, SEED);
    let candidates: Vec<At> = area(0..64).filter(|&(cx, cz)| state.is_structure_chunk("ws:desert_only", ChunkPos::new(cx, cz))).collect();
    // 小屋转了以后中心在区块角的 x、z ±3 格（四分之一格 4c−1 或 4c），那一列从上到下都不是沙漠，原版就不生成
    let no_desert = |&(cx, cz): &At| {
        let column = |qx: i32, qz: i32| (MIN_Y >> 2..=MAX_Y >> 2).all(|qy| DIRECT.0.noise_biome(qx, qy, qz).name() != "minecraft:desert");
        (4 * cx - 2..=4 * cx + 1).all(|qx| (4 * cz - 2..=4 * cz + 1).all(|qz| column(qx, qz)))
    };
    let dry = spread(&candidates, no_desert);
    let outside: Vec<At> = candidates.iter().zip(dry).filter(|(_, d)| *d).map(|(c, _)| *c).collect();
    assert!(outside.len() >= 10, "前提：ws:desert_only 选中、周围又没有沙漠的区块不少于 10 个，实际 {} 个（候选 {} 个）", outside.len(), candidates.len());
    for (cx, cz) in outside {
        let found = BARE.structure_starts(cx, cz).iter().any(|s| &*s.structure == "ws:desert_only");
        assert!(!found, "区块 ({cx}, {cz}) 周围没有沙漠，却有 ws:desert_only 的起点");
    }
}

// vanilla-structures / 结构起点照原版算 / 和算的先后无关
#[test]
fn starts_same_in_any_order() {
    let list: Vec<At> = area(16..48).collect();
    let first = build(false, &[pack()]);
    let seq: Vec<Vec<Sig>> = list.iter().map(|&c| sigs(&first, c)).collect();
    let second = build(false, &[pack()]);
    let rev: Vec<At> = list.iter().rev().copied().collect();
    let mut par = spread(&rev, |&c| sigs(&second, c));
    par.reverse();
    let total: usize = seq.iter().map(Vec::len).sum();
    assert!(total >= 5, "前提：这一片里的起点不少于 5 个，实际 {total} 个");
    for ((c, a), b) in list.iter().zip(&seq).zip(&par) {
        assert!(a == b, "区块 {c:?} 的起点和算的先后有关：\n顺序单线程 {a:?}\n倒序八线程 {b:?}");
    }
}

// vanilla-structures / 结构放进第一次生成的列 / 方块和模板一致
#[test]
fn blocks_match_template() {
    let data = data_of(&BARE);
    let s = pick("ws:thin", |s| clear(&WIDE, s));
    assert_eq!(s.pieces.iter().map(|p| p.bounding_box.y_span()).collect::<Vec<_>>(), [5, 4], "前提：ws:thin 两片，第 0 片是小屋（高 5）、第 1 片是小间（高 4）");
    let w = World::make(&BARE, &chunks_of(&s.bounding_box, 0));
    let want = expected(data, &s);
    let mut written = 0;
    for (&(x, y, z), &state) in &want {
        let Some(id) = engine(data, state) else { continue };
        let got = w.get(x, y, z);
        assert!(got == id, "({x}, {y}, {z}) 模板写的是 {}，游戏里是 {}", data.blocks().text(state), world::name_of(got));
        written += 1;
    }
    assert!(written >= 100, "写了的格子不少于 100 个，实际 {written} 个");
    for (piece, (template, fin)) in s.pieces.iter().zip([("ws:hut", "minecraft:cobblestone"), ("ws:annex", "minecraft:oak_planks")]) {
        let t = data.template(template).unwrap_or_else(|| panic!("读不了模板 {template}"));
        let jigsaws: Vec<BlockPos> =
            t.palettes[0].iter().filter(|b| name(data, b.state) == "minecraft:jigsaw").map(|b| b.pos.rotate(piece.rotation).add(piece.position)).collect();
        assert_eq!(jigsaws.len(), 1, "前提：模板 {template} 里有一个拼图方块");
        for p in jigsaws {
            assert!(piece.bounding_box.contains(p), "前提：拼图方块转好的位置 {p:?} 在这一片的包围盒里");
            assert_eq!(ident(w.get(p.x, p.y, p.z)), fin, "{template} 的拼图方块的位置 {p:?} 上要是它的 final_state");
        }
        for (x, y, z) in cells_of(&piece.bounding_box) {
            assert!(ident(w.get(x, y, z)) != "minecraft:jigsaw", "({x}, {y}, {z}) 留着拼图方块");
        }
    }
}

// vanilla-structures / 结构放进第一次生成的列 / 方块和模板一致（两个结构叠在一起的地方，后放的盖先放的）
#[test]
fn later_structure_overwrites_earlier() {
    let data = data_of(&BARE);
    let ids = data.all_structure_ids();
    // 放的先后：生成步骤、结构在注册表里的次序、起点区块（design.md D4）
    let rank = |s: &StructureStart| (data.structure(&s.structure).map(|j| j.step), ids.iter().position(|id| *id == &*s.structure), s.chunk.x, s.chunk.z);
    for big in [false, true] {
        let (list, range) = pool(big);
        let inside = |s: &StructureStart| range.contains(&s.chunk.x) && range.contains(&s.chunk.z);
        for (i, a) in list.iter().enumerate().filter(|(_, a)| inside(a)) {
            for b in list[i + 1..].iter().filter(|b| inside(b) && touch(a, b)) {
                let (first, last) = if rank(a) <= rank(b) { (a, b) } else { (b, a) };
                let (early, late) = (expected(data, first), expected(data, last));
                // 两个都写了、写的不一样、又没有第三个结构碰到的格子
                let third = |p: P| list.iter().any(|o| !same(o, a) && !same(o, b) && in_piece(std::slice::from_ref(o), p));
                let both = |(p, state): (&P, &structure::BlockState)| {
                    let (new, old) = (engine(data, *state)?, engine(data, *early.get(p)?)?);
                    (new != old && !third(*p)).then_some((*p, new, old))
                };
                let cells: Vec<(P, BlockId, BlockId)> = late.iter().filter_map(both).collect();
                if cells.is_empty() {
                    continue;
                }
                let chunks: BTreeSet<At> = cells.iter().map(|&((x, _, z), _, _)| (x >> 4, z >> 4)).collect();
                let w = World::make(&BARE, &chunks.into_iter().collect::<Vec<_>>());
                for ((x, y, z), new, old) in cells {
                    let (new, old, got) = (world::name_of(new), world::name_of(old), world::name_of(w.get(x, y, z)));
                    assert!(got == new, "({x}, {y}, {z})：{} 先写 {old}，{} 后写 {new}，游戏里是 {got}", first.structure, last.structure);
                }
                return;
            }
        }
    }
    panic!("前提不成立：区块 −144..208 里没有两个结构的片叠在一起、写的方块又不一样的地方");
}

// vanilla-structures / 结构放进第一次生成的列 / 引擎没有的方块
#[test]
fn unknown_blocks_are_skipped() {
    let odd = [("minecraft:glowstone", 2u64), ("minecraft:netherrack", 4), ("minecraft:quartz_block", 3)];
    assert!(odd.iter().all(|(block, _)| reg().default_of(block).is_none()), "前提：引擎的方块表里没有这三种方块");
    let data = data_of(&BARE);
    let s = pick("ws:odd", |s| clear(&WIDE, s) && quiet(&WIDE, s));
    let chunks = chunks_of(&s.bounding_box, 0);
    let w = World::make(&BARE, &chunks);
    let mut seen: BTreeMap<String, u64> = BTreeMap::new();
    for (&(x, y, z), &state) in &expected(data, &s) {
        let block = name(data, state);
        if odd.iter().any(|(o, _)| *o == block) {
            *seen.entry(block.to_owned()).or_default() += 1;
            let changed = w.col(x, z).1.contains_key(&cell(x, y, z));
            assert!(!changed, "({x}, {y}, {z}) 模板里是引擎没有的 {block}，这一格该和没结构时相同，却成了 {}", world::name_of(w.get(x, y, z)));
        }
    }
    let per_piece: BTreeMap<String, u64> = odd.iter().map(|(o, n)| (o.to_string(), *n)).collect();
    assert_eq!(seen, per_piece, "前提：一片 ws:odd 里三种方块的格数");
    // 新建的生成器只生成这一个起点盖到的列：计数等于这一片里的个数
    let fresh = build(false, &[pack()]);
    chunks.iter().for_each(|&(cx, cz)| drop(fresh.structures(cx, cz)));
    let skipped: BTreeMap<String, u64> = fresh.structure_skipped().into_iter().collect();
    assert_eq!(skipped, per_piece, "生成器的计数要等于放下的这一片里引擎没有的方块的个数");
}

// vanilla-structures / 结构放进第一次生成的列 / 跨区块的片不断开
#[test]
fn piece_across_chunks_is_whole() {
    let s = pick("ws:plain", |s| clear(&WIDE, s));
    let chunks = chunks_of(&s.bounding_box, 0);
    assert!(chunks.len() >= 2, "前提：ws:plain 的平台跨至少两个区块，实际盖到 {chunks:?}");
    let (a, b) = (build(false, &[pack()]), build(false, &[pack()]));
    let forward: Vec<Option<Baked>> = chunks.iter().map(|&(cx, cz)| a.structures(cx, cz)).collect();
    let mut backward: Vec<Option<Baked>> = chunks.iter().rev().map(|&(cx, cz)| b.structures(cx, cz)).collect();
    backward.reverse();
    for ((c, x), y) in chunks.iter().zip(&forward).zip(&backward) {
        assert!(x.is_some(), "区块 {c:?} 被平台盖到，却没有结构的差别");
        assert!(x == y, "区块 {c:?} 的差别和生成的先后有关");
    }
    // 各列合起来和整片一次算出来的相同（两个生成器的差别已经比过，看一个就够）
    let (data, w) = (data_of(&a), World::make(&a, &chunks));
    let want = expected(data, &own(&a, &s));
    assert_eq!(want.len(), 408, "前提：平台一片写 408 格");
    for (&(x, y, z), &state) in &want {
        let got = w.get(x, y, z);
        assert!(Some(got) == engine(data, state), "({x}, {y}, {z}) 整片算的是 {}，游戏里是 {}", data.blocks().text(state), world::name_of(got));
    }
    let count = |block: &str| cells_of(&s.pieces[0].bounding_box).filter(|&(x, y, z)| w.get(x, y, z) == block_for(block)).count();
    assert_eq!(count("minecraft:stone_bricks"), 400, "平台的石砖");
    assert_eq!(count("minecraft:oak_log[axis=y]"), 8, "平台上的原木");
}

// vanilla-structures / 结构改地形 / 四种都改了地形
#[test]
fn four_adaptations_change_terrain() {
    let all: Vec<&StructureStart> = WIDE.iter().map(|s| &**s).collect();
    for (structure, beard) in [("ws:thin", true), ("ws:box", true), ("ws:bury", false), ("ws:capsule", false)] {
        // 要比片正下方的两种，挑陆地上的（起始片的底面不低于海平面）
        let s = pick(structure, |s| clear(&WIDE, s) && (!beard || s.pieces[0].bounding_box.min.y >= DIRECT.1));
        assert!(s.terrain_adaptation != TerrainAdjustment::None, "前提：{structure} 要改地形");
        let w = World::make(&BARE, &chunks_of(&s.bounding_box, 0));
        // 不在任何一片的包围盒里的差别就是地形的变化。别的结构也可能碰到这些列：值按全部结构算，另外只按这一个起点算一遍，数它自己改了多少格
        let mut by_chunk: HashMap<At, (Beardifier, Beardifier)> = HashMap::new();
        let mut own_cells = 0;
        let mut columns: HashMap<At, bool> = HashMap::new();
        for (x, y, z) in w.diffs().filter(|&p| !in_piece(&WIDE, p)) {
            let c = ChunkPos::new(x >> 4, z >> 4);
            let (everyone, alone) = by_chunk.entry((c.x, c.z)).or_insert_with(|| (Beardifier::for_structures_in_chunk(&all, c), Beardifier::for_structures_in_chunk(&[&*s], c)));
            // 密度变了以后地表规则在这一列重铺，分界挪到的格子本身的值可以是 0：按列看
            let reached = *columns.entry((x, z)).or_insert_with(|| (BARE.height().min_y()..BARE.height().min_y() + BARE.height().height()).any(|y| everyone.sample(x, y, z) != 0.0));
            assert!(reached, "{structure}：({x}, {y}, {z}) 的地形变了（成了 {}），Beardifier 在这一列却全是 0", world::name_of(w.get(x, y, z)));
            own_cells += (alone.sample(x, y, z) != 0.0) as usize;
        }
        assert!(own_cells >= 20, "{structure}：它改的地形不少于 20 格，实际 {own_cells} 格");
        if beard {
            let b = s.pieces[0].bounding_box;
            let under: Vec<At> = (b.min.z..=b.max.z).flat_map(|z| (b.min.x..=b.max.x).map(move |x| (x, z))).collect();
            let solid = |id: BlockId| id != AIR && reg().state(id).fluid == 0;
            let solid = under.iter().filter(|&&(x, z)| solid(w.get(x, b.min.y - 1, z))).count();
            assert!(solid * 10 >= under.len() * 9, "{structure}：起始片正下方一格实心的不少于九成，实际 {solid}/{}", under.len());
        }
    }
}

// vanilla-structures / 结构改地形 / none 不改地形
#[test]
fn none_keeps_terrain() {
    let s = pick("ws:plain", |s| quiet(&WIDE, s));
    assert!(s.terrain_adaptation == TerrainAdjustment::None, "前提：ws:plain 不改地形");
    // 只看它盖到的列：这些列离别的改地形的结构够远（见 quiet），再往外一圈就不一定了
    let w = World::make(&BARE, &chunks_of(&s.bounding_box, 0));
    let mut inside = 0;
    for (x, y, z) in w.diffs() {
        assert!(in_piece(&WIDE, (x, y, z)), "({x}, {y}, {z}) 不在任何一片的包围盒里，地形却变了（成了 {}）", world::name_of(w.get(x, y, z)));
        inside += 1;
    }
    assert!(inside >= 100, "前提：平台自己写的格子在差别里，不少于 100 格，实际 {inside} 格");
}

// vanilla-structures / 结构改地形 / 远处不受影响
#[test]
fn far_columns_untouched() {
    // 周围 3 个区块以内没有任何起点的包围盒；8..56 里的列，够得着它的起点都在 WIDE 里
    let far = |c: &At| !WIDE.iter().any(|s| chunks_of(&s.bounding_box, 3).contains(c));
    let columns: Vec<At> = area(8..56).filter(far).collect();
    assert!(columns.len() >= 5, "前提：离所有起点都超过 3 个区块的列不少于 5 个，实际 {} 个", columns.len());
    for (cx, cz) in columns.into_iter().take(64) {
        assert!(BARE.structures(cx, cz).is_none(), "不放地物：区块 ({cx}, {cz}) 离所有起点都远，差别该是空的");
        assert!(FULL.structures(cx, cz).is_none(), "放地物：区块 ({cx}, {cz}) 离所有起点都远，差别该是空的");
    }
}

/// 落在森林里、周围两个区块内有树的小屋（起始片带屋顶的结构），和它周围两圈的列（带地物）。
static FOREST: LazyLock<(Arc<StructureStart>, World)> = LazyLock::new(|| {
    for big in [false, true] {
        let (list, range) = pool(big);
        let hut = |s: &&Arc<StructureStart>| ["ws:thin", "ws:box", "ws:twice", "ws:mix_a"].iter().any(|h| *h == &*s.structure);
        for s in list.iter().filter(hut).filter(|s| range.contains(&s.chunk.x) && range.contains(&s.chunk.z) && clear(list, s)) {
            let c = s.pieces[0].bounding_box.center();
            if !FULL.biome(c.x, c.y, c.z).is_some_and(|b| b.name().contains("forest")) {
                continue;
            }
            let b = &s.bounding_box;
            let w = World::make(&FULL, &chunks_of(b, 2));
            if w.leaves(b.min.y - 16..b.max.y + 48) > 0 {
                return (own(&FULL, s), w);
            }
        }
    }
    panic!("前提不成立：区块 −144..208 里没有落在森林里、周围有树的小屋");
});

// vanilla-structures / 结构附近的地物看得见结构 / 树不长进屋里
#[test]
fn trees_stay_out_of_house() {
    let (s, w) = &*FOREST;
    let data = data_of(&FULL);
    let b = &s.bounding_box;
    assert!(w.leaves(b.min.y - 16..b.max.y + 48) > 0, "前提：{} 周围两个区块内有树", s.structure);
    let keep = ["minecraft:oak_planks", "minecraft:cobblestone", "minecraft:oak_log", "minecraft:oak_slab", "minecraft:glass", "minecraft:chest", "minecraft:stone_bricks"];
    let want = expected(data, s);
    let mut kept = 0;
    for (&(x, y, z), &state) in want.iter().filter(|(_, st)| keep.iter().any(|k| *k == name(data, **st))) {
        let got = w.get(x, y, z);
        assert!(Some(got) == engine(data, state), "({x}, {y}, {z}) 模板写的 {} 不能被替换，游戏里成了 {}", data.blocks().text(state), world::name_of(got));
        kept += 1;
    }
    assert!(kept >= 200, "前提：小屋加小间里不能被替换的方块不少于 200 格，实际 {kept} 格");
    for (x, y, z) in s.pieces.iter().flat_map(|piece| cells_of(&piece.bounding_box)) {
        let got = w.get(x, y, z);
        assert!(!reg().tag(got, "minecraft:leaves"), "({x}, {y}, {z}) 在片的包围盒里，却有树叶 {}", world::name_of(got));
        let own_log = want.get(&(x, y, z)).is_some_and(|st| name(data, *st) == "minecraft:oak_log");
        assert!(!reg().tag(got, "minecraft:logs") || own_log, "({x}, {y}, {z}) 在片的包围盒里，有不是模板写的原木 {}", world::name_of(got));
    }
}

// vanilla-structures / 结构的结果确定 / 换次序和线程
#[test]
fn diffs_same_in_any_order() {
    let s = pick("ws:thin", |_| true);
    let list: Vec<At> = (s.chunk.z - 4..s.chunk.z + 4).flat_map(|z| (s.chunk.x - 4..s.chunk.x + 4).map(move |x| (x, z))).collect();
    let first = build(true, &[pack()]);
    let seq: Vec<Option<Baked>> = list.iter().map(|&(cx, cz)| first.structures(cx, cz)).collect();
    let second = build(true, &[pack()]);
    let rev: Vec<At> = list.iter().rev().copied().collect();
    let mut par = spread(&rev, |&(cx, cz)| second.structures(cx, cz));
    par.reverse();
    let some = seq.iter().filter(|d| d.as_ref().is_some_and(|d| !d.blocks.is_empty())).count();
    assert!(some >= 4, "前提：这 8×8 个区块里有差别的列不少于 4 个，实际 {some} 个");
    for ((c, a), b) in list.iter().zip(&seq).zip(&par) {
        let size = |d: &Option<Baked>| d.as_ref().map(|d| (d.blocks.len(), d.mobs.len()));
        assert!(a == b, "区块 {c:?} 的差别和生成的先后、线程有关：顺序单线程 {:?}（格数、生物数），倒序八线程 {:?}", size(a), size(b));
    }
}

// vanilla-structures / 结构的结果确定 / 没有结构集时不变
#[test]
fn no_structure_sets_changes_nothing() {
    let tmp = empty_pack("unchanged");
    let (none, empty) = (build(true, &[]), build(true, &[tmp.0.clone()]));
    // 森林里：那座小屋周围 8×8 个区块
    let at = FOREST.0.chunk;
    let list: Vec<At> = (at.z - 4..at.z + 4).flat_map(|z| (at.x - 4..at.x + 4).map(move |x| (x, z))).collect();
    let column = |t: &Terrain, (cx, cz): At| t.column(cx, cz, 0).expect("原版地形不用等数据");
    let (a, b) = (spread(&list, |&c| column(&none, c)), spread(&list, |&c| column(&empty, c)));
    assert!(a.iter().map(|col| leaves(col, MIN_Y..MAX_Y + 1)).sum::<usize>() > 0, "前提：这一片是森林，有树");
    for ((&(cx, cz), p), q) in list.iter().zip(&a).zip(&b) {
        assert_same(p, q, &format!("区块 ({cx}, {cz})，不装包和装一个不含结构集的包"));
        assert!(none.structures(cx, cz).is_none(), "不装包：区块 ({cx}, {cz}) 的差别该是空的");
        assert!(empty.structures(cx, cz).is_none(), "装不含结构集的包：区块 ({cx}, {cz}) 的差别该是空的");
    }
}

// ---------------- 远景（design.md D6） ----------------

use world::lod::{TopOverrides, canopy};
use world::terrain_gen::Ground;
use world::vanilla::STRUCTURE_SET;

/// 同 [`build`]（放地物），只是带一份生成记录：记在里面的列算"去过的"。
fn build_past(packs: &[PathBuf], generated: &Generated) -> Terrain {
    let packs = &packs.iter().cloned().map(world::PackAt::Path).collect::<Vec<_>>();
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let stem = p.overworld.clone();
    let settings = stem.settings.clone();
    let ctx = GeneratorContext { seed: SEED, settings: &settings, dimension: &p.overworld.dimension, jar: Some(&JAR), bare: &[], generated, table: None, biome_tags: &r.biome_tags, packs };
    r.create(p.id, stem, &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

/// 远景的一格：取样的那一列、地面、树冠（顶和方块，没有是 AIR）。
#[derive(Clone, Copy, PartialEq, Debug)]
struct FarCell {
    at: At,
    ground: Ground,
    crown: (i32, BlockId),
}

impl FarCell {
    /// 这一格最高画到哪：有树冠是树冠顶，没有是地面（或水面）。
    fn height(&self) -> i32 {
        let floor = self.ground.top.max(self.ground.water);
        if self.crown.1 != AIR { self.crown.0.max(floor) } else { floor }
    }
}

/// 远景一格宽 `1 << cell` 那一级里盖住 (x, z) 的那一格。问法同 `vanilla_features_far.rs` 的 `far`：
/// 先 `grounds` 再 `canopy`（细的两级 `canopy` 会把地面换成装饰完的）。格子对齐到格宽的整数倍，取样在格子中间
/// （`lod::mesh_tile` 也是这样对齐的）：宽 1 格取的就是 (x, z)，宽 2 格取的是 x、z 都是奇数的那一列。
fn far_cell(t: &Terrain, x: i32, z: i32, cell: u32) -> FarCell {
    let step = 1i32 << cell;
    let (x0, z0) = ((x >> cell) << cell, (z >> cell) << cell);
    let mut ground = t.grounds(x0, z0, step, 1).expect("原版地形不用等数据");
    let crowns = canopy(t, 1, &mut ground, cell, x0, z0, &TopOverrides::new());
    assert_eq!((ground.len(), crowns.len()), (1, 1), "只问了一格");
    FarCell { at: (x0 + step / 2, z0 + step / 2), ground: ground[0], crown: crowns[0] }
}

/// (x, z) 这一列最高的方块 y：(有结构的列, 没结构的列)。全是空气是 None。
///
/// 口径照规格：远景画得出来的方块，即整格的方块（`SOLID_RENDER`）、树叶，和不含水的半砖、楼梯、玻璃；花草不算。
fn tops(w: &World, x: i32, z: i32) -> (Option<i32>, Option<i32>) {
    let plain = &w.col(x, z).0;
    let roof = |id: BlockId| reg().state(id).fluid == 0 && ["_slab", "_stairs", "glass"].iter().any(|e| ident(id).ends_with(e));
    let seen = |id: BlockId| id != AIR && (reg().state(id).flag(world::blocks::flag::SOLID_RENDER) || ident(id).ends_with("_leaves") || roof(id));
    let high = |get: &dyn Fn(i32) -> BlockId| (MIN_Y..=MAX_Y).rev().find(|&y| seen(get(y)));
    (high(&|y| w.get(x, y, z)), high(&|y| plain.get((x & 15) as usize, y, (z & 15) as usize)))
}

/// 这一列是不是墙而且比得出差别：屋顶（`roof` 那一层，小屋是半砖、小间是玻璃）是有结构时最高的画得出来的方块，
/// 下面一格是整格的（墙顶），没结构时最高的比墙顶低。
fn roofed(w: &World, x: i32, z: i32, roof: i32) -> bool {
    let (with, without) = tops(w, x, z);
    let wall = reg().state(w.get(x, roof - 1, z)).flag(world::blocks::flag::SOLID_RENDER);
    wall && with == Some(roof) && without.is_some_and(|y| y < roof - 1)
}

/// 远景场景用的小屋：不和别的结构相交的 hut 结构（先找 `ws:thin`）的起点、它盖到的列（放地物、带结构的差别），
/// 和两个合 [`roofed`] 的列：一个在小屋的墙上（一格宽 1 格那一级问它），一个在小间的墙上、x、z 都是奇数（一格宽 2 格
/// 那一级取样到它；小屋的角总在偶数坐标上，墙上没有这样的列，小间错开 7 格才有）。
static FAR_HUT: LazyLock<(Arc<StructureStart>, World, At, At)> = LazyLock::new(|| {
    for structure in ["ws:thin", "ws:box", "ws:twice", "ws:mix_a"] {
        let fits = |s: &&Arc<StructureStart>| &*s.structure == structure && (0..64).contains(&s.chunk.x) && (0..64).contains(&s.chunk.z) && clear(&WIDE, s);
        for s in WIDE.iter().filter(fits) {
            // 第 0 片是小屋（7×5×7，最上面一层 y=4 整层是半砖）
            let b = s.pieces[0].bounding_box;
            if b.y_span() != 5 || s.pieces.len() != 2 {
                continue;
            }
            let w = World::make(&FULL, &chunks_of(&s.bounding_box, 0));
            let walls = |b: BoundingBox| (b.min.z..=b.max.z).flat_map(move |z| (b.min.x..=b.max.x).map(move |x| (x, z))).filter(|&(x, z)| roofed(&w, x, z, b.max.y)).collect::<Vec<At>>();
            let (hut, annex) = (walls(b), walls(s.pieces[1].bounding_box));
            let odd = |&&(x, z): &&At| x & 1 == 1 && z & 1 == 1;
            if let (Some(&one), Some(&two)) = (hut.first(), annex.iter().find(odd)) {
                return (s.clone(), w, one, two);
            }
        }
    }
    panic!("前提不成立：区块 0..64 里没有这样的小屋：不和别的结构相交，屋顶那一层是最高的方块，又比没结构时的地面高出两格以上");
});

// vanilla-structures / 远景里看得见近处的结构 / 细的两级有结构
//
// `FULL` 的生成记录是空的，每一列都没去过。一格宽 1 格那一级问墙上的一列；规格正文说一格宽 2 格那一级也用有结构的列，
// 所以再问它取样到的一列（那一列也在屋顶底下）。一格宽 4 格及以上不要求有结构，不比。
//
// 期望照规格："有结构的列在那里最高的远景画得出来的方块"。两列都在墙上，墙上面是屋顶：
// 一列是半砖，一列是玻璃，远景都画（openspec 变更 far-roofs）。
#[test]
fn far_fine_levels_show_structure() {
    let (s, w, one, two) = &*FAR_HUT;
    for (cell, (x, z), piece, roofing) in [(0u32, *one, 0, "minecraft:oak_slab"), (1, *two, 1, "minecraft:glass")] {
        let roof = s.pieces[piece].bounding_box.max.y;
        let step = 1 << cell;
        let f = far_cell(&FULL, x, z, cell);
        assert_eq!(f.at, (x, z), "前提：一格宽 {step} 格那一级取样的正是 ({x}, {z}) 这一列");
        let (with, without) = tops(w, x, z);
        let with = with.expect("前提：有结构的列不是空的");
        assert_eq!((with, ident(w.get(x, roof, z))), (roof, roofing), "前提：({x}, {z}) 在 {} 第 {piece} 片的墙上，最高的是屋顶", s.structure);
        assert!(without.is_some_and(|y| y < with), "前提：({x}, {z}) 有结构时最高的方块（y = {with}）高于没结构时的（{without:?}）");
        assert_eq!(
            f.height(),
            with,
            "一格宽 {step} 格：远景在 ({x}, {z}) 的高度要等于有结构的列在那里的最高方块 y = {with}（{}）；远景的地面是 y = {} 的 {}，树冠 {:?}；没结构时最高的方块在 {without:?}",
            world::name_of(w.get(x, with, z)),
            f.ground.top,
            world::name_of(f.ground.id),
            (f.crown.1 != AIR).then(|| (f.crown.0, world::name_of(f.crown.1))),
        );
    }
}

// vanilla-structures / 远景里看得见近处的结构（正文：去过的列照旧用没有结构的列加存下来的改动）
//
// 同一座小屋、同样两列：小屋盖到的列和周围一圈记成"在没有结构集的名单下生成过"（没装包的世界的名单，原版地物照旧有），
// 带这份生成记录、装着包重建地形。这些列的远景要和没装包的世界一模一样（地面和树冠都比，和半砖算不算高度无关）。
// 存下来的改动（`TopOverrides`）是 `Streamer` 那边的事，这里不带。
#[test]
fn far_visited_columns_stay_plain() {
    let (s, _, one, two) = &*FAR_HUT;
    let plain = build(true, &[]);
    let set = plain.feature_set();
    let structured = |set: &[String]| set.iter().any(|n| n.starts_with(STRUCTURE_SET));
    assert!(!structured(&set), "前提：没装包的世界的名单里没有结构集，实际 {set:?}");
    assert!(structured(&FULL.feature_set()), "前提：装着包的世界的名单里有结构集，实际 {:?}", FULL.feature_set());

    let visited = chunks_of(&s.bounding_box, 1);
    let mut past = Generated::default();
    past.set_current(set.clone());
    visited.iter().for_each(|&c| past.mark(c));
    for &c in &visited {
        assert_eq!(past.set_of(c), Some(&set), "前提：列 {c:?} 记成了在没有结构集的名单下生成过");
    }
    let old = build_past(&[pack()], &past);
    assert_eq!(old.structure_sets(), TEN, "前提：重建的地形装着包，结构集照常启用");
    assert!(old.structure_starts(s.chunk.x, s.chunk.z).iter().any(|o| same(o, s)), "前提：重建的地形里这个起点还在");

    for (cell, (x, z)) in [(0u32, *one), (1, *two)] {
        let step = 1 << cell;
        assert!(visited.contains(&(x >> 4, z >> 4)), "前提：({x}, {z}) 所在的列记成去过了");
        let (fresh, want, got) = (far_cell(&FULL, x, z, cell), far_cell(&plain, x, z, cell), far_cell(&old, x, z, cell));
        assert_eq!(want.at, (x, z), "前提：一格宽 {step} 格那一级取样的正是 ({x}, {z}) 这一列");
        // 没去过时这一格的远景和没结构时不一样，下面那条才比得出东西
        assert!(fresh != want, "前提：一格宽 {step} 格：({x}, {z}) 没去过时远景里有结构，和没结构时不一样；两边都是 {want:?}");
        assert!(got == want, "一格宽 {step} 格：({x}, {z}) 去过了，远景要和没有结构时一样：\n去过的 {got:?}（高 {}）\n没结构 {want:?}（高 {}）", got.height(), want.height());
    }
}

// biome-spawns / 结构换掉名单 / 数据包里的结构
#[test]
fn spawn_overrides_follow_the_references() {
    use world::biome::{SpawnBox, SpawnEntry};
    // 测试包的 `ws:box` 加上两条：creature 看逐片的，monster 看整个包围盒、不许生成
    let t = temp("spawn-overrides");
    copy_dir(&pack(), &t.0);
    let file = t.0.join("data/ws/worldgen/structure/box.json");
    let mut j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    j["spawn_overrides"] = json!({
        "creature": { "bounding_box": "piece", "spawns": [{ "type": "minecraft:cat", "weight": 1, "count": 1 }] },
        "monster": { "bounding_box": "full", "spawns": [] },
    });
    std::fs::write(&file, j.to_string()).unwrap();
    let g = build(false, &[t.0.clone()]);

    let s = pick("ws:box", |s| s.pieces.len() > 1);
    let corners = |b: &BoundingBox| [[b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z]];
    let mine = |l: &[SpawnBox]| l.iter().find(|b| b.bounds == corners(&s.bounding_box)).cloned();
    let touched = chunks_of(&s.bounding_box, 0);
    for &(cx, cz) in &touched {
        let b = mine(&g.spawn_boxes(cx, cz)).unwrap_or_else(|| panic!("区块 ({cx}, {cz}) 碰到了 {:?}，应当有它", s.bounding_box));
        assert_eq!(b.pieces, s.pieces.iter().map(|p| corners(&p.bounding_box)).collect::<Vec<_>>());
    }
    for c in chunks_of(&s.bounding_box, 1).into_iter().filter(|c| !touched.contains(c)) {
        assert_eq!(mine(&g.spawn_boxes(c.0, c.1)), None, "区块 {c:?} 没碰到它");
    }

    let b = mine(&g.spawn_boxes(s.chunk.x, s.chunk.z)).unwrap();
    let cat = SpawnEntry { kind: "minecraft:cat".into(), weight: 1, count: [1, 1] };
    let piece = corners(&s.pieces[0].bounding_box)[0];
    assert_eq!((b.at(piece, "creature"), b.at(piece, "monster"), b.at(piece, "ambient")), (Some(&[cat][..]), Some(&[][..]), None));
    // 包围盒往外扩了 12 格，它的角不在哪一片里
    let corner = b.bounds[0];
    assert_eq!((b.at(corner, "creature"), b.at(corner, "monster")), (None, Some(&[][..])));
    let out = [corner[0] - 1, corner[1], corner[2]];
    assert_eq!(b.at(out, "monster"), None);

    // 装包以前就生成过的列里没有这个结构，也就不换名单
    let mut past = Generated::default();
    past.set_current(build(false, &[]).feature_set());
    past.mark((s.chunk.x, s.chunk.z));
    let old = build_past(&[t.0.clone()], &past);
    assert_eq!(mine(&old.spawn_boxes(s.chunk.x, s.chunk.z)), None);
    // 对照：没写 spawn_overrides 的包
    assert!(BARE.spawn_boxes(s.chunk.x, s.chunk.z).is_empty());
}
