//! 埋藏的宝藏那一片在自编的小地形上（openspec 变更 vanilla-structures，specs/vanilla-coded-structures/spec.md 的
//! 「埋藏的宝藏」，design.md D4）。和原版整块比的在 `mods/vanilla_extra/tests/scenario/jar_coded_structures.rs`。
//! 不读官方 jar，期望照原版 `BuriedTreasurePieces`、`StructurePiece.reorient` 写。

use levelgen::feature::*;
use levelgen::{BiomeKey, RandomSource};
use std::collections::BTreeMap;

const MIN_Y: i32 = 0;
const HEIGHT: i32 = 128;
/// 放宝藏的那一列。
const X: i32 = 9;
const Z: i32 = 9;

fn state(name: &str) -> State {
    State::by_name(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 底下 `floor` 这一种方块直到 `top`（不含），上面到 y 64 是水，再上面是空气；写过的格子记在 `changes` 里。
struct Sea {
    floor: State,
    top: i32,
    cells: BTreeMap<(i32, i32, i32), State>,
    changes: BTreeMap<(i32, i32, i32), State>,
    random: RandomSource,
}

impl Sea {
    fn new(floor: &str) -> Self {
        Self { floor: state(floor), top: 40, cells: BTreeMap::new(), changes: BTreeMap::new(), random: RandomSource::xoroshiro(0) }
    }
}

impl WorldGenLevel for Sea {
    fn min_y(&self) -> i32 {
        MIN_Y
    }
    fn height(&self) -> i32 {
        HEIGHT
    }
    fn sea_level(&self) -> i32 {
        63
    }
    fn seed(&self) -> i64 {
        0
    }
    fn get_block(&self, p: BlockPos) -> State {
        if let Some(&s) = self.cells.get(&(p.x, p.y, p.z)) {
            return s;
        }
        match p.y {
            y if !(MIN_Y..MIN_Y + HEIGHT).contains(&y) => State::AIR,
            y if y < self.top => self.floor,
            ..64 => state("minecraft:water[level=0]"),
            _ => State::AIR,
        }
    }
    fn set_block(&mut self, p: BlockPos, s: State) -> bool {
        self.cells.insert((p.x, p.y, p.z), s);
        self.changes.insert((p.x, p.y, p.z), s);
        true
    }
    /// 只用得上海底高度图：最高的不是空气也不是水的格子再往上一格。
    fn surface(&self, _: Heightmap, x: i32, z: i32) -> i32 {
        let water = state("minecraft:water[level=0]");
        (MIN_Y..MIN_Y + HEIGHT).rev().find(|&y| ![State::AIR, water].contains(&self.get_block(BlockPos::new(x, y, z)))).map_or(MIN_Y, |y| y + 1)
    }
    fn biome(&self, _: BlockPos) -> BiomeKey {
        BiomeKey::of("minecraft:beach")
    }
    fn random(&mut self) -> &mut RandomSource {
        &mut self.random
    }
}

fn place(sea: &mut Sea) -> Option<(BlockPos, i64)> {
    let data = FeatureData::from_files(std::iter::empty::<(&str, &[u8])>()).expect("空的数据读不了");
    place_treasure(&data, sea, &mut WorldgenRandom::new(12345), X, Z)
}

/// 能力 vanilla-coded-structures / 埋藏的宝藏 / 旁边是水
#[test]
fn buried_treasure_next_to_water() {
    let water = state("minecraft:water[level=0]");
    let stone = state("minecraft:stone");
    let sand = state("minecraft:sand");
    let mut sea = Sea::new("minecraft:stone");
    // 那一列最高的石头顶上就是放箱子的格子，原来是水；四面先全是石头，再把北面、东面换掉
    let y = sea.top;
    for (dx, dz) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
        sea.cells.insert((X + dx, y, Z + dz), stone);
    }
    sea.cells.insert((X, y, Z - 1), water);
    sea.cells.insert((X + 1, y, Z), water);
    sea.cells.insert((X + 1, y - 1, Z), water);
    let at = |dx, dy, dz| BlockPos::new(X + dx, y + dy, Z + dz);
    assert!(sea.get_block(at(0, 0, 0)) == water && sea.get_block(at(0, 1, 0)) == water, "前提：放箱子的格子和上面是水");
    assert!(sea.get_block(at(0, -1, 0)) == stone, "前提：下面是石头");
    assert!(sea.get_block(at(0, 0, -1)) == water && sea.get_block(at(0, -1, -1)) == stone, "前提：北面是水，北面的下面是石头");
    assert!(sea.get_block(at(1, 0, 0)) == water && sea.get_block(at(1, -1, 0)) == water, "前提：东面和东面的下面都是水");

    let (pos, _) = place(&mut sea).expect("下面是石头，应当放得下");
    assert_eq!((pos.x, pos.y, pos.z), (X, y, Z), "箱子的位置");
    assert_eq!(sea.get_block(at(0, 0, -1)), sand, "北面变成沙子");
    assert_eq!(sea.get_block(at(1, 0, 0)), stone, "东面变成石头");
    assert_eq!(sea.get_block(at(0, 1, 0)), sand, "上面的水变成沙子");
    let chest = sea.get_block(pos);
    assert!(chest.name().starts_with("minecraft:chest["), "放的是箱子：{}", chest.name());
    // 四面都是实心的：默认朝北，照 reorient 依次试北、南、西，最后朝东
    assert_eq!(chest.get("facing"), Some("east"), "箱子的朝向");
    let changed: Vec<_> = sea.changes.keys().copied().collect();
    let mut want: Vec<_> = [at(0, 0, 0), at(0, 0, -1), at(1, 0, 0), at(0, 1, 0)].map(|p| (p.x, p.y, p.z)).to_vec();
    want.sort();
    assert_eq!(changed, want, "别的格子没有动");
}

/// 世界顶层是石头时，箱子的位置已经越界，不能生成战利品或消耗种子。
#[test]
fn treasure_above_build_height_has_no_loot() {
    let data = FeatureData::from_files(std::iter::empty::<(&str, &[u8])>()).unwrap();
    let mut sea = Sea::new("minecraft:stone");
    sea.top = MIN_Y + HEIGHT;
    let mut random = WorldgenRandom::new(12345);
    assert_eq!(place_treasure(&data, &mut sea, &mut random, X, Z), None);
    assert_eq!(random.next_long(), WorldgenRandom::new(12345).next_long());
}

/// 能力 vanilla-coded-structures / 埋藏的宝藏：一直到底都没有合适的方块，什么也不放。
#[test]
fn buried_treasure_without_suitable_block_places_nothing() {
    let mut sea = Sea::new("minecraft:gravel");
    assert_eq!(sea.surface(Heightmap::OceanFloorWg, X, Z), sea.top, "前提：从海底往下找");
    let allowed = ["minecraft:sandstone", "minecraft:stone", "minecraft:andesite", "minecraft:granite", "minecraft:diorite"].map(state);
    assert!((MIN_Y..sea.top).all(|y| !allowed.contains(&sea.get_block(BlockPos::new(X, y, Z)))), "前提：这一列没有合适的方块");
    assert_eq!(place(&mut sea).map(|(p, seed)| (p.x, p.y, p.z, seed)), None);
    assert!(sea.changes.is_empty(), "不该动任何方块：{:?}", sea.changes.len());
}

/// 只存非空气的格子，所有经世界接口读取方块的调用都计数。
struct CountingLevel {
    cells: BTreeMap<BlockPos, State>,
    reads: std::cell::Cell<usize>,
    random: RandomSource,
}

impl CountingLevel {
    fn new() -> Self {
        Self {
            cells: BTreeMap::new(),
            reads: std::cell::Cell::new(0),
            random: RandomSource::xoroshiro(0),
        }
    }
}

impl WorldGenLevel for CountingLevel {
    fn min_y(&self) -> i32 {
        MIN_Y
    }
    fn height(&self) -> i32 {
        384
    }
    fn sea_level(&self) -> i32 {
        63
    }
    fn seed(&self) -> i64 {
        0
    }
    fn get_block(&self, pos: BlockPos) -> State {
        self.reads.set(self.reads.get() + 1);
        self.cells.get(&pos).copied().unwrap_or(State::AIR)
    }
    fn set_block(&mut self, pos: BlockPos, state: State) -> bool {
        assert!((self.min_y()..self.min_y() + self.height()).contains(&pos.y), "写入的高度越界：{pos:?}");
        if state == State::AIR {
            self.cells.remove(&pos);
        } else {
            self.cells.insert(pos, state);
        }
        true
    }
    fn surface(&self, _: Heightmap, _: i32, _: i32) -> i32 {
        unreachable!("按给定坐标放模板，无需查询高度图");
    }
    fn biome(&self, _: BlockPos) -> BiomeKey {
        BiomeKey::of("minecraft:beach")
    }
    fn random(&mut self) -> &mut RandomSource {
        &mut self.random
    }
}

fn fence_data() -> FeatureData {
    FeatureData::from_files([
        ("data/minecraft/tags/block/fences.json", br##"{"values":["#minecraft:wooden_fences"]}"##.as_slice()),
        ("data/minecraft/tags/block/wooden_fences.json", br#"{"values":["minecraft:oak_fence"]}"#.as_slice()),
    ])
    .expect("读不到橡木栅栏的标签")
}

/// 能力 vanilla-coded-structures / 沉船 / 重复位置影响水和熔岩的取舍
#[test]
fn template_waterlogging_keeps_duplicate_order() {
    let mut level = CountingLevel::new();
    let a = BlockPos::new(X, 64, Z);
    let b = a.offset(0, 0, -1);
    let c = a.offset(0, 0, 1);
    let water_pos = b.offset(0, 0, -1);
    let lava_pos = c.offset(1, 0, 0);
    let water = state("minecraft:water[level=0]");
    let lava = state("minecraft:lava[level=0]");
    level.set_block(water_pos, water);
    level.set_block(lava_pos, lava);

    let dry = state("minecraft:oak_fence[waterlogged=false]");
    let blocks = [a, b, a, c].map(|pos| TemplateBlock { pos, state: dry, has_nbt: false });
    place_blocks(&fence_data(), &mut level, &blocks);

    // 第一遍 B 先含水，第二个 A 接着含水，C 因而先读到北边的水源，再无须读东边的熔岩源。
    let wet = state("minecraft:oak_fence[waterlogged=true]");
    assert_eq!(level.get_block(a), wet.with("north", "true").with("south", "true"), "A 含水并连向南北两边");
    assert_eq!(level.get_block(b), wet.with("south", "true"), "B 含水并连向南边的 A");
    assert_eq!(level.get_block(c), wet.with("north", "true"), "C 取北边的水并连向 A");
    assert_eq!(level.get_block(water_pos), water, "北边原有的水源保留");
    assert_eq!(level.get_block(lava_pos), lava, "东边原有的熔岩源保留");
    assert_eq!(level.cells.len(), 5, "只有三格栅栏和两格液体源");
}

/// 能力 vanilla-coded-structures / 沉船 / 逆序灌水的方块读取次数
#[test]
fn template_waterlogging_reverse_path_has_linear_reads() {
    const LENGTH: i32 = 300;
    let mut level = CountingLevel::new();
    let water_pos = BlockPos::new(X, LENGTH + 1, Z);
    let water = state("minecraft:water[level=0]");
    level.set_block(water_pos, water);

    // 从下往上提交，水只能从顶端逐格向下传。两端都留有邻居更新所需的高度余量。
    let dry = state("minecraft:oak_fence[waterlogged=false]");
    let blocks: Vec<_> = (1..=LENGTH)
        .map(|y| TemplateBlock { pos: BlockPos::new(X, y, Z), state: dry, has_nbt: false })
        .collect();
    place_blocks(&fence_data(), &mut level, &blocks);
    let reads = level.reads.get();

    let wet = state("minecraft:oak_fence[waterlogged=true]");
    for block in &blocks {
        assert_eq!(level.get_block(block.pos), wet, "第 {} 层应是含水且四面不相连的栅栏", block.pos.y);
    }
    assert_eq!(level.get_block(water_pos), water, "顶端原有的水源保留");
    assert_eq!(level.cells.len(), blocks.len() + 1, "只有竖列上的栅栏和顶端水源");

    // 预算包含放置、灌水和形状更新。逐轮全扫仅遍历候选就要至少 45150 次读取。
    let limit = 100 * blocks.len();
    assert!(reads <= limit, "放置 {} 格读取了 {reads} 次，超过上限 {limit}", blocks.len());
}
