//! 规格 levelgen-features 的场景测试里不读官方 jar 的部分：范围、确定性。数据全部自编。

use levelgen::BiomeKey;
use levelgen::feature::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const SEA_LEVEL: i32 = 63;

/// 方块按坐标排好，比较和合并都用它。
type Changes = BTreeMap<(i32, i32, i32), State>;

const FILES: &[(&str, &str)] = &[
    // 标签
    ("data/minecraft/tags/block/air.json", r#"{"values":["minecraft:air","minecraft:void_air","minecraft:cave_air"]}"#),
    ("data/minecraft/tags/block/leaves.json", r#"{"values":["minecraft:oak_leaves","minecraft:birch_leaves"]}"#),
    ("data/minecraft/tags/block/logs.json", r#"{"values":["minecraft:oak_log","minecraft:birch_log"]}"#),
    ("data/minecraft/tags/block/prevents_nearby_leaf_decay.json", r##"{"values":["#minecraft:logs"]}"##),
    ("data/minecraft/tags/block/dirt.json", r#"{"values":["minecraft:dirt","minecraft:coarse_dirt","minecraft:rooted_dirt"]}"#),
    ("data/minecraft/tags/block/grass_blocks.json", r#"{"values":["minecraft:grass_block","minecraft:podzol","minecraft:mycelium"]}"#),
    (
        "data/minecraft/tags/block/substrate_overworld.json",
        r##"{"values":["#minecraft:dirt","#minecraft:grass_blocks"]}"##,
    ),
    (
        "data/minecraft/tags/block/supports_vegetation.json",
        r##"{"values":["#minecraft:substrate_overworld","minecraft:farmland"]}"##,
    ),
    (
        "data/minecraft/tags/block/cannot_replace_below_tree_trunk.json",
        r##"{"values":["#minecraft:dirt","minecraft:podzol"]}"##,
    ),
    (
        "data/minecraft/tags/block/replaceable_by_trees.json",
        r##"{"values":["#minecraft:leaves","minecraft:poppy","minecraft:dandelion","minecraft:short_grass","minecraft:tall_grass","minecraft:water"]}"##,
    ),
    (
        "data/minecraft/tags/block/blocks_motion_no_leaves.json",
        r##"{"values":["#minecraft:logs","#minecraft:dirt","#minecraft:grass_blocks","minecraft:stone","minecraft:pumpkin"]}"##,
    ),
    (
        "data/minecraft/tags/block/blocks_motion.json",
        r##"{"values":["#minecraft:blocks_motion_no_leaves","#minecraft:leaves"]}"##,
    ),
    (
        "data/minecraft/tags/block/blocks_motion_in_heightmap_no_leaves.json",
        r##"{"values":["#minecraft:blocks_motion_no_leaves"]}"##,
    ),
    ("data/minecraft/tags/block/blocks_motion_in_heightmap.json", r##"{"values":["#minecraft:blocks_motion"]}"##),
    ("data/minecraft/tags/block/features_cannot_replace.json", r#"{"values":["minecraft:bedrock"]}"#),
    ("data/minecraft/tags/fluid/water.json", r#"{"values":["minecraft:water","minecraft:flowing_water"]}"#),
    ("data/minecraft/tags/fluid/lava.json", r#"{"values":["minecraft:lava","minecraft:flowing_lava"]}"#),
    // 地物
    (
        "data/test/worldgen/block_state_provider/soil.json",
        r#"{"type":"minecraft:rule_based","rules":[{
            "if_true":{"type":"minecraft:not","predicate":{"type":"minecraft:matching_block_tag","tag":"minecraft:cannot_replace_below_tree_trunk"}},
            "then":{"id":"minecraft:dirt"}}]}"#,
    ),
    // 树冠从上到下的半径是 3、3、4、4、5
    (
        "data/test/worldgen/feature/wide_tree.json",
        r#"{"type":"minecraft:tree","below_trunk_provider":"test:soil","decorators":[],"ignore_vines":true,
            "foliage_placer":{"type":"minecraft:blob_foliage_placer","height":4,"offset":0,"radius":4},
            "foliage_provider":{"id":"minecraft:oak_leaves","properties":{"distance":"7","persistent":"false","waterlogged":"false"}},
            "minimum_size":{"type":"minecraft:two_layers_feature_size"},
            "trunk_placer":{"type":"minecraft:straight_trunk_placer","base_height":7,"height_rand_a":2,"height_rand_b":0},
            "trunk_provider":{"id":"minecraft:oak_log","properties":{"axis":"y"}}}"#,
    ),
    (
        "data/test/worldgen/feature/small_tree.json",
        r#"{"type":"minecraft:tree","below_trunk_provider":"test:soil","decorators":[],"ignore_vines":true,
            "foliage_placer":{"type":"minecraft:blob_foliage_placer","height":3,"offset":0,"radius":2},
            "foliage_provider":{"id":"minecraft:birch_leaves","properties":{"distance":"7","persistent":"false","waterlogged":"false"}},
            "minimum_size":{"type":"minecraft:two_layers_feature_size"},
            "trunk_placer":{"type":"minecraft:straight_trunk_placer","base_height":5,"height_rand_a":2,"height_rand_b":0},
            "trunk_provider":{"id":"minecraft:birch_log","properties":{"axis":"y"}}}"#,
    ),
    (
        "data/test/worldgen/feature/trees.json",
        r#"{"type":"minecraft:random_selector","default":{"feature":"test:wide_tree","placement":[]},
            "features":[{"chance":0.5,"feature":{"feature":"test:small_tree","placement":[]}}]}"#,
    ),
    (
        "data/test/worldgen/feature/flowers.json",
        r#"{"type":"minecraft:simple_block","to_place":{"type":"minecraft:weighted","entries":[
            {"data":"minecraft:poppy","weight":2},{"data":"minecraft:dandelion","weight":1}]}}"#,
    ),
    (
        "data/test/worldgen/feature/grass.json",
        r#"{"type":"minecraft:simple_block","to_place":{"id":"minecraft:short_grass"}}"#,
    ),
    (
        "data/test/worldgen/feature/tall_grass.json",
        r#"{"type":"minecraft:simple_block","to_place":{"id":"minecraft:tall_grass","properties":{"half":"lower"}}}"#,
    ),
    (
        "data/test/worldgen/feature/pumpkin.json",
        r#"{"type":"minecraft:simple_block","to_place":{"id":"minecraft:pumpkin"}}"#,
    ),
    // 放置配置
    (
        "data/test/worldgen/placed_feature/trees.json",
        r#"{"feature":"test:trees","placement":[
            {"type":"minecraft:count","count":{"type":"minecraft:weighted_list","distribution":[{"data":3,"weight":3},{"data":5,"weight":1}]}},
            {"type":"minecraft:in_square"},
            {"type":"minecraft:surface_water_depth_filter","max_water_depth":0},
            {"type":"minecraft:heightmap","heightmap":"OCEAN_FLOOR"},
            {"type":"minecraft:block_predicate_filter","predicate":{"type":"minecraft:would_survive","state":"minecraft:oak_sapling"}},
            {"type":"minecraft:biome"}]}"#,
    ),
    (
        "data/test/worldgen/placed_feature/flowers.json",
        r#"{"feature":"test:flowers","placement":[
            {"type":"minecraft:in_square"},
            {"type":"minecraft:heightmap","heightmap":"MOTION_BLOCKING"},
            {"type":"minecraft:biome"},
            {"type":"minecraft:count","count":32},
            {"type":"minecraft:offset",
             "x":{"type":"minecraft:trapezoid","max":6,"min":-6,"plateau":0},
             "y":{"type":"minecraft:trapezoid","max":2,"min":-2,"plateau":0},
             "z":{"type":"minecraft:trapezoid","max":6,"min":-6,"plateau":0}},
            {"type":"minecraft:block_predicate_filter","predicate":{"type":"minecraft:matching_block_tag","tag":"minecraft:air"}}]}"#,
    ),
    (
        "data/test/worldgen/placed_feature/grass.json",
        r#"{"feature":"test:grass","placement":[
            {"type":"minecraft:count","count":20},
            {"type":"minecraft:in_square"},
            {"type":"minecraft:heightmap","heightmap":"WORLD_SURFACE_WG"},
            {"type":"minecraft:biome"},
            {"type":"minecraft:block_predicate_filter","predicate":{"type":"minecraft:matching_block_tag","tag":"minecraft:air"}}]}"#,
    ),
    (
        "data/test/worldgen/placed_feature/tall_grass.json",
        r#"{"feature":"test:tall_grass","placement":[
            {"type":"minecraft:count","count":8},
            {"type":"minecraft:in_square"},
            {"type":"minecraft:heightmap","heightmap":"MOTION_BLOCKING"},
            {"type":"minecraft:biome"},
            {"type":"minecraft:block_predicate_filter","predicate":{"type":"minecraft:matching_block_tag","tag":"minecraft:air"}}]}"#,
    ),
    (
        "data/test/worldgen/placed_feature/pumpkin.json",
        r#"{"feature":"test:pumpkin","placement":[
            {"type":"minecraft:count","count":2},
            {"type":"minecraft:in_square"},
            {"type":"minecraft:heightmap","heightmap":"MOTION_BLOCKING"},
            {"type":"minecraft:biome"},
            {"type":"minecraft:block_predicate_filter","predicate":{"type":"minecraft:matching_block_tag","tag":"minecraft:air"}}]}"#,
    ),
    // 群系：名字用原版的，内容自编
    (
        "data/minecraft/worldgen/biome/plains.json",
        r##"{"carvers":[],"downfall":0.4,"effects":{"water_color":"#3f76e4"},"has_precipitation":true,"temperature":0.8,
            "features":[[],[],[],[],["test:pumpkin"],[],[],[],[],["test:flowers","test:trees","test:grass"],[]]}"##,
    ),
    (
        "data/minecraft/worldgen/biome/forest.json",
        r##"{"carvers":[],"downfall":0.8,"effects":{"water_color":"#3f76e4"},"has_precipitation":true,"temperature":0.7,
            "features":[[],[],[],[],[],[],[],[],[],["test:trees","test:tall_grass","test:grass"],[]]}"##,
    ),
];

fn data() -> Arc<FeatureData> {
    let files = FILES.iter().map(|&(path, text)| (path, text.as_bytes()));
    Arc::new(FeatureData::from_files(files).expect("自编的数据读不了"))
}

fn state(name: &str) -> State {
    State::by_name(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn block_name(s: State) -> String {
    s.name().split('[').next().unwrap().to_string()
}

/// 方块和 distance 以外的属性。
fn without_distance(s: &State) -> String {
    let name = s.name();
    let Some((block, props)) = name.split_once('[') else { return name };
    let props: Vec<&str> = props.trim_end_matches(']').split(',').filter(|p| !p.starts_with("distance=")).collect();
    format!("{block}[{}]", props.join(","))
}

fn sorted(changes: Vec<(BlockPos, State)>) -> Changes {
    let count = changes.len();
    let map: Changes = changes.into_iter().map(|(p, s)| ((p.x, p.y, p.z), s)).collect();
    assert_eq!(map.len(), count, "changes 里同一格出现了两次");
    map
}

/// 地表高度由函数给出的一个区块：石头、三层土、草方块，海平面以下灌水。
fn chunk(data: &FeatureData, cx: i32, cz: i32, height: impl Fn(i32, i32) -> i32) -> Arc<FeatureChunk> {
    let [stone, dirt, grass, water] =
        ["minecraft:stone", "minecraft:dirt", "minecraft:grass_block[snowy=false]", "minecraft:water[level=0]"].map(state);
    Arc::new(FeatureChunk::from_fn(data, [cx, cz], -64, 384, |x, y, z| {
        let top = height(cx * 16 + x as i32, cz * 16 + z as i32);
        match y {
            y if y < top - 3 => stone,
            y if y < top || (y == top && top < SEA_LEVEL - 1) => dirt,
            y if y == top => grass,
            y if y < SEA_LEVEL => water,
            _ => State::AIR,
        }
    }))
}

/// 在中心区块 (0, 0) 的 3×3 平地上放一棵 wide_tree，树干在 (x, 65, z)。
/// 返回改动，以及放完以后读 `outside` 各格的结果。
fn plant(data: &FeatureData, x: i32, z: i32, outside: &[(i32, i32, i32)]) -> (Changes, Vec<State>) {
    let chunks = std::array::from_fn(|i| chunk(data, i as i32 % 3 - 1, i as i32 / 3 - 1, |_, _| 64));
    let biome = |_: i32, _: i32, _: i32| BiomeKey::of("minecraft:plains");
    let mut region = Region::new(data, chunks, 1, SEA_LEVEL, &biome);
    let tree = data.feature("test:wide_tree").expect("wide_tree 解析不了");
    let mut random = WorldgenRandom::new(20261225);
    assert!(tree.place(data, &mut region, &mut random, BlockPos::new(x, 65, z)), "({x}, {z}) 的树没放成");
    let read = outside.iter().map(|&(x, y, z)| region.get_block(BlockPos::new(x, y, z))).collect();
    (sorted(region.changes()), read)
}

/// 3×3 区块的范围。
fn inside(&(x, _, z): &(i32, i32, i32)) -> bool {
    (-16..32).contains(&x) && (-16..32).contains(&z)
}

/// 场景：靠边的大树
#[test]
fn big_tree_at_the_edge() {
    let data = data();
    let (middle, _) = plant(&data, 8, 8, &[]);
    assert!(middle.keys().all(inside));
    // 四条边、两个角；树干离边 1 格或就在最边上一格
    for (x, z) in [(30, 8), (-15, 8), (8, 31), (8, -16), (31, 31), (-15, -16)] {
        let moved: Changes = middle.iter().map(|(&(bx, by, bz), &s)| ((bx + x - 8, by, bz + z - 8), s)).collect();
        let (expected, cut): (Changes, Changes) = moved.into_iter().partition(|(p, _)| inside(p));
        // 前提：平移后确实有树叶在范围外，树干和一部分树叶在范围内
        assert!(cut.len() >= 20, "({x}, {z})：树冠只伸出去 {} 格", cut.len());
        let kinds: BTreeSet<String> = expected.values().map(|&s| block_name(s)).collect();
        assert!(kinds.contains("minecraft:oak_log") && kinds.contains("minecraft:oak_leaves"), "{kinds:?}");

        let outside: Vec<_> = cut.keys().copied().collect();
        let (edge, read) = plant(&data, x, z, &outside);
        assert!(!edge.is_empty());
        assert!(edge.keys().all(inside), "({x}, {z})：改到了范围外");
        assert!(read.iter().all(|&s| s == State::AIR), "({x}, {z})：范围外读出了方块");
        // 不比 distance：原版 updateLeaves 会把同一格放进几个距离桶，后弹出的盖掉先写的，
        // 结果随 HashSet 的遍历次序变，次序由绝对坐标定，平移以后本来就不一定相同。
        let diff: Vec<_> = expected
            .keys()
            .chain(edge.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|p| (p, expected.get(p).map(without_distance), edge.get(p).map(without_distance)))
            .filter(|(_, want, got)| want != got)
            .collect();
        assert!(diff.is_empty(), "({x}, {z})：{} 格不同（位置、应为、实为）：{:?}", diff.len(), &diff[..diff.len().min(10)]);
    }
}

/// 起伏的地形，低处在水下。
fn hills(x: i32, z: i32) -> i32 {
    let wave = |v: i32, period: i32| (v.rem_euclid(period) - period / 2).abs();
    60 + wave(x + z / 3, 26) / 2 + wave(z - x / 4, 38) / 3
}

/// 两个群系，分界在一片区块的中间。
fn biome(qx: i32, _: i32, qz: i32) -> BiomeKey {
    BiomeKey::of(if qx + qz / 2 < 6 { "minecraft:plains" } else { "minecraft:forest" })
}

fn decorator(data: &Arc<FeatureData>) -> Decorator {
    Decorator::new(data.clone(), &[BiomeKey::of("minecraft:plains"), BiomeKey::of("minecraft:forest")])
        .expect("建不了 Decorator")
}

/// 在没装饰过的地形上装饰一个区块。
fn decorate(data: &FeatureData, decorator: &Decorator, seed: i64, cx: i32, cz: i32) -> Changes {
    let chunks = std::array::from_fn(|i| chunk(data, cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1, hills));
    let mut region = Region::new(data, chunks, seed, SEA_LEVEL, &biome);
    let mut biomes = Vec::new();
    for qz in (cz - 1) * 4..(cz + 2) * 4 {
        for qx in (cx - 1) * 4..(cx + 2) * 4 {
            // 群系不随高度变，取一层就全了
            let key = biome(qx, 0, qz);
            if !biomes.contains(&key) {
                biomes.push(key);
            }
        }
    }
    decorator.decorate(&mut region, cx, cz, biomes);
    sorted(region.changes())
}

/// 6×6 个区块，z 再 x 的次序；跨过坐标 0。
fn area() -> Vec<(i32, i32)> {
    (-3..3).flat_map(|cz| (-3..3).map(move |cx| (cx, cz))).collect()
}

fn merge(all: &[Changes]) -> Changes {
    all.iter().flatten().map(|(&p, &s)| (p, s)).collect()
}

/// 场景：换线程数和次序
#[test]
fn thread_count_and_order() {
    const SEED: i64 = 8_675_309;
    let area = area();

    let data1 = data();
    let decorator1 = decorator(&data1);
    let single: Vec<Changes> = area.iter().map(|&(cx, cz)| decorate(&data1, &decorator1, SEED, cx, cz)).collect();

    // 另建一份数据，免得沾上第一次留下的缓存；次序用固定的步长打乱（和 36 互质）
    let data2 = data();
    let decorator2 = decorator(&data2);
    let order: Vec<usize> = (0..area.len()).map(|i| (i * 23 + 17) % area.len()).collect();
    assert_eq!(order.iter().collect::<BTreeSet<_>>().len(), area.len());
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Changes>>> = Mutex::new(vec![None; area.len()]);
    let start = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                start.wait();
                while let Some(&i) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (cx, cz) = area[i];
                    let changes = decorate(&data2, &decorator2, SEED, cx, cz);
                    results.lock().unwrap()[i] = Some(changes);
                }
            });
        }
    });
    let threaded: Vec<Changes> = results.into_inner().unwrap().into_iter().map(Option::unwrap).collect();

    // 前提：各种地物都放出来了，并且有区块改到了邻居的格子
    let merged = merge(&single);
    let kinds: BTreeSet<String> = merged.values().map(|&s| block_name(s)).collect();
    for name in ["oak_log", "oak_leaves", "birch_log", "birch_leaves", "poppy", "dandelion", "short_grass", "tall_grass", "pumpkin"] {
        assert!(kinds.contains(&format!("minecraft:{name}")), "没放出 {name}，只有 {kinds:?}");
    }
    let crossing = area
        .iter()
        .zip(&single)
        .filter(|((cx, cz), changes)| changes.keys().any(|&(x, _, z)| (x >> 4, z >> 4) != (*cx, *cz)))
        .count();
    assert!(crossing > 0, "没有区块改到邻居的格子");

    for (i, &(cx, cz)) in area.iter().enumerate() {
        assert!(single[i] == threaded[i], "区块 ({cx}, {cz}) 两次的改动不同");
    }
    assert!(merged == merge(&threaded), "合并后的方块不同");
}

/// 需求「结果确定」：同一个种子两次相同，换种子不同
#[test]
fn same_seed_same_result() {
    let data = data();
    let decorator = decorator(&data);
    let first = decorate(&data, &decorator, 42, 0, 0);
    assert!(!first.is_empty(), "什么都没放");
    assert!(first == decorate(&data, &decorator, 42, 0, 0), "同一个种子两次的结果不同");
    assert!(first != decorate(&data, &decorator, 43, 0, 0), "换了种子结果还一样");
}
