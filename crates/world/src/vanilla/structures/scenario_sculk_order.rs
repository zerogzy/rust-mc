//! 只保留城市的一片幽匿和与它交叠的结构。起点和地形放进下层缓存，走实际的拼片、重放和装饰清单。
use super::*;
use crate::biome::Tags;
use crate::generator::DimensionType;
use structure::{Rotation, TerrainAdjustment};

const CITY: &str = "minecraft:ancient_city";
const LATER: &str = "rmc_test:later";

fn setup(x: i32, sand: Option<BlockPos>) -> (Gen, Structures, StructureStart) {
    let jar = assets::find_jar(None).unwrap();
    let mut g = Gen::new(&jar, 12345, DimensionType::overworld().height, &Tags::new()).unwrap();
    g.decorate = false;
    let pack = modtest::RulesDir::new();
    std::fs::create_dir_all(pack.path().join("data/rmc_test/worldgen/structure")).unwrap();
    pack.write("data/rmc_test/worldgen/structure/later.json", r##"{
        "type":"minecraft:shipwreck", "biomes":"#minecraft:is_overworld", "is_beached":false,
        "step":"vegetal_decoration", "spawn_overrides":{}
    }"##);
    pack.write("data/rmc_test/worldgen/structure/last.json", r##"{
        "type":"minecraft:buried_treasure", "biomes":"#minecraft:is_overworld",
        "step":"top_layer_modification", "spawn_overrides":{}
    }"##);
    let sets = BTreeSet::from([Identifier::parse("minecraft:ancient_cities").unwrap()]);
    let loaded = load(&jar, &[pack.path().to_owned()], &sets).unwrap();
    let source = Structures::new(loaded.clone());
    let starts = source.starts_at(&g, 11, -11);
    let mut city = (**starts.iter().find(|s| &*s.structure == CITY).unwrap()).clone();
    let mut piece = city.pieces.iter().find(|p| p.element.text() == "feature:minecraft:sculk_patch_ancient_city").unwrap().clone();
    piece.position = BlockPos::new(x, 64, 9);
    piece.bounding_box = BoundingBox::new(x, 64, 9, x, 64, 9);
    city.chunk = ChunkPos::new(0, 0);
    city.bounding_box = piece.bounding_box;
    city.terrain_adaptation = TerrainAdjustment::None;
    city.pieces = vec![piece];
    let stone = State::by_name("minecraft:stone").unwrap();
    for cz in -1..=1 {
        for cx in -1..=2 {
            g.bare.get(cx, cz, || {
                let mut chunk = FeatureChunk::from_fn(&g.features, [cx, cz], -64, 384, |_, y, _| if y < 64 { stone } else { State::AIR });
                if let Some(p) = sand.filter(|p| (p.x >> 4, p.z >> 4) == (cx, cz)) {
                    chunk.set(&g.features, p.x, p.y, p.z, State::by_name("minecraft:sand").unwrap());
                }
                chunk
            });
        }
    }
    (g, Structures::new(loaded), city)
}

fn later(s: &Structures, cells: Vec<(BlockPos, State)>) -> StructureStart {
    let index = |id| s.loaded.data.placement_index(id).unwrap();
    assert!(index(CITY) < index(LATER));
    s.ships.get(1, 0, || vec![(LATER.into(), Arc::new(Ship { cells, data: vec![], marked: vec![], living: vec![] }))]);
    StructureStart {
        structure: LATER.into(), pieces: vec![], chunk: ChunkPos::new(1, 0), terrain_adaptation: TerrainAdjustment::None,
        bounding_box: BoundingBox::new(16, 63, 0, 31, 64, 15),
        coded: Some(CodedPiece::Ship(ShipPiece { template: "minecraft:shipwreck/upsidedown_full", corner: BlockPos::new(16, 0, 0), rotation: Rotation::None, beached: false })),
    }
}

// vanilla-extra-structures / 启用的结构集 / 远古城市和原版一样
#[test]
fn jar_later_template_restores_stone_outside_city() {
    let (g, s, city) = setup(15, None);
    // 换成一层石头的沉船模板。与地形相同也要写，才盖得住先从西边蔓延过来的幽匿。
    let stone = State::by_name("minecraft:stone").unwrap();
    let cells = (16..32).flat_map(|x| (0..16).map(move |z| (BlockPos::new(x, 63, z), stone))).collect();
    let ship = later(&s, cells);
    s.regions.get(0, 0, || vec![Arc::new(city), Arc::new(ship)]);
    assert_eq!(s.refs(&g, 1, 0).len(), 1);
    let list = s.list(&g, 1, 0).unwrap();
    let patches = s.patches(&g, 1, 0).unwrap();
    let spill: Vec<_> = patches.chunk(1, 0).unwrap().cells.iter().filter(|(p, b)| p.y == 63 && b.block().name() == "minecraft:sculk").collect();
    assert!(!spill.is_empty(), "前提：幽匿越过城市边界替换了石头");
    for (p, _) in spill {
        assert!(!list.by_chunk[4].iter().any(|e| e.cell == cell(p.x, p.y, p.z)), "后放的模板应恢复石头，装饰清单仍然改写了 {p:?}");
    }
}

// vanilla-extra-structures / 启用的结构集 / 远古城市和原版一样
#[test]
fn jar_earlier_treasure_blocks_city_patch_origin() {
    let (g, s, city) = setup(9, None);
    let treasure = StructureStart {
        structure: "minecraft:buried_treasure".into(), pieces: vec![], chunk: city.chunk, terrain_adaptation: TerrainAdjustment::None,
        bounding_box: city.bounding_box, coded: Some(CodedPiece::Treasure { x: 9, z: 9 }),
    };
    s.regions.get(0, 0, || vec![Arc::new(city), Arc::new(treasure)]);
    let list = s.list(&g, 0, 0).unwrap();
    assert_eq!(list.chests.len(), 1);
    assert_eq!(list.chests[0].1, glam::IVec3::new(9, 64, 9));
    let patches = s.patches(&g, 0, 0).unwrap();
    for (x, z) in nine(0, 0) {
        assert!(patches.chunk(x, z).unwrap().cells.is_empty(), "起点已有宝箱，幽匿不应写入 ({x},{z})");
    }
}

// 城市的邻块先放模板再埋宝藏。26.3 BuriedTreasurePieces 在箱子旁把水填成沙子。
#[test]
fn jar_treasure_restores_sand_over_delayed_water_in_final_column() {
    let side = BlockPos::new(26, 64, 9);
    let (g, s, city) = setup(1, Some(side));
    let water = State::by_name("minecraft:water").unwrap();
    let ship = later(&s, vec![(side, water)]);
    let treasure = StructureStart {
        structure: "rmc_test:last".into(), pieces: vec![], chunk: ship.chunk, terrain_adaptation: TerrainAdjustment::None,
        bounding_box: BoundingBox::new(25, 64, 9, 25, 64, 9), coded: Some(CodedPiece::Treasure { x: 25, z: 9 }),
    };
    let index = |id| s.loaded.data.placement_index(id).unwrap();
    assert!(index(LATER) < index("rmc_test:last"));
    s.regions.get(0, 0, || vec![Arc::new(city), Arc::new(ship), Arc::new(treasure)]);
    assert_eq!(g.bare(1, 0).get(26, 64, 9), State::by_name("minecraft:sand").unwrap());
    assert_eq!(s.terrain(&g, 1, 0).get(26, 64, 9), water);
    let col = g.decorated_on(1, 0, 0, Some(&s));
    let list = s.list(&g, 1, 0).unwrap();
    assert_eq!(list.chests.len(), 1);
    assert_eq!(list.chests[0].1, glam::IVec3::new(25, 64, 9));
    assert_eq!(col.get(10, 64, 9), crate::SAND, "输出列不能留下模板的水");
}

// vanilla-extra-structures / 启用的结构集 / 远古城市和原版一样
#[test]
fn jar_earlier_feature_lowers_treasure_and_leaves_city_origin_open() {
    let (g, s, city) = setup(10, None);
    let treasure = StructureStart {
        structure: "minecraft:buried_treasure".into(), pieces: vec![], chunk: city.chunk, terrain_adaptation: TerrainAdjustment::None,
        bounding_box: BoundingBox::new(9, 64, 9, 9, 64, 9), coded: Some(CodedPiece::Treasure { x: 9, z: 9 }),
    };
    s.regions.get(0, 0, || vec![Arc::new(city), Arc::new(treasure)]);
    // 在拼片后的任务表里插入更早的地物和模板。模板只留箱子下的幽匿，旁边仍是石头，
    // 所以宝藏应下沉一格，不能在城市斑块的起点 (10,64,9) 填沙子。
    let feature = g.decor.placed_feature("minecraft:sculk_patch_ancient_city").unwrap();
    let stone = State::by_name("minecraft:stone").unwrap();
    let mut cells = Vec::new();
    for x in 0..16 {
        for z in 0..16 {
            if (x, z) != (9, 9) {
                cells.push((BlockPos::new(x, 63, z), stone));
            }
            cells.push((BlockPos::new(x, 64, z), State::AIR));
            cells.push((BlockPos::new(x, 65, z), State::AIR));
        }
    }
    let refs = s.refs(&g, 0, 0);
    let mut built = s.build(&g, (0, 0), &refs, &[None, None], &g.bare(0, 0), s.loaded.data.placement_index(CITY));
    assert!(built.jobs[0].step > 0);
    built.jobs.insert(0, Job {
        step: 0, index: 0,
        tasks: vec![Task::Container, Task::Feature(feature, BlockPos::new(9, 64, 9)), Task::Template(cells)],
    });
    s.built.get(0, 0, || built);
    let list = s.list(&g, 0, 0).unwrap();
    assert_eq!(list.chests.len(), 1);
    assert_eq!(list.chests[0].1, glam::IVec3::new(9, 63, 9), "前提：先放的地物换掉了上层石头");
    let patches = s.patches(&g, 0, 0).unwrap();
    assert!(patches.chunk(0, 0).unwrap().cells.iter().any(|(p, b)| p.y == 63 && b.block().name() == "minecraft:sculk"),
        "宝藏在下一层，城市的幽匿应能蔓延");
}

// vanilla-extra-structures / 启用的结构集 / 远古城市和原版一样
#[test]
fn jar_city_origin_cannot_see_next_chunks_delayed_template() {
    let (g, s, mut city) = setup(15, None);
    // 起点六面都是空气。东边的石墙到下一个区块的宝藏放完才出现。
    city.pieces[0].position = BlockPos::new(15, 65, 9);
    city.pieces[0].bounding_box = BoundingBox::new(15, 65, 9, 15, 65, 9);
    city.bounding_box = BoundingBox::new(15, 65, 9, 16, 65, 9);
    let treasure = StructureStart {
        structure: "minecraft:buried_treasure".into(), pieces: vec![], chunk: ChunkPos::new(1, 0), terrain_adaptation: TerrainAdjustment::None,
        bounding_box: BoundingBox::new(25, 64, 9, 25, 64, 9), coded: Some(CodedPiece::Treasure { x: 25, z: 9 }),
    };
    s.regions.get(0, 0, || vec![Arc::new(city), Arc::new(treasure)]);
    let refs = s.refs(&g, 1, 0);
    let mut east = s.build(&g, (1, 0), &refs, &[None, None], &g.bare(1, 0), s.loaded.data.placement_index(CITY));
    assert_eq!(east.jobs.len(), 2);
    assert!(matches!(east.jobs[0].tasks.as_slice(), [Task::Treasure { .. }]));
    let stone = State::by_name("minecraft:stone").unwrap();
    east.before = Some(east.chunk.clone());
    let mut wall = Vec::new();
    for z in 0..16 {
        for y in 64..72 {
            Arc::make_mut(&mut east.chunk).set(&g.features, 16, y, z, stone);
            wall.push((BlockPos::new(16, y, z), stone));
        }
    }
    let step = east.jobs[0].step + 1;
    assert!(step < east.jobs[1].step);
    east.jobs.insert(1, Job { step, index: 0, tasks: vec![Task::Template(wall)] });
    s.built.get(1, 0, || east);
    let patches = s.patches(&g, 0, 0).unwrap();
    for (x, z) in nine(0, 0) {
        assert!(patches.chunk(x, z).unwrap().cells.is_empty(), "起点没有支撑，不应蔓延到 ({x},{z})");
    }
    assert_eq!(g.decorated_on(1, 0, 0, Some(&s)).get(0, 65, 9), crate::STONE);
}
