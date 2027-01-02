//! 只保留城市的一片幽匿和与它交叠的结构。起点和地形放进下层缓存，走实际的拼片、重放和装饰清单。
use super::*;
use crate::biome::Tags;
use crate::generator::DimensionType;
use structure::{Rotation, TerrainAdjustment};

const CITY: &str = "minecraft:ancient_city";
const LATER: &str = "rmc_test:later";

fn setup(x: i32) -> (Gen, Structures, StructureStart) {
    let jar = assets::find_jar(None).unwrap();
    let mut g = Gen::new(&jar, 12345, DimensionType::overworld().height, &Tags::new()).unwrap();
    g.decorate = false;
    let pack = modtest::RulesDir::new();
    std::fs::create_dir_all(pack.path().join("data/rmc_test/worldgen/structure")).unwrap();
    pack.write("data/rmc_test/worldgen/structure/later.json", r##"{
        "type":"minecraft:shipwreck", "biomes":"#minecraft:is_overworld", "is_beached":false,
        "step":"vegetal_decoration", "spawn_overrides":{}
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
            g.bare.get(cx, cz, || FeatureChunk::from_fn(&g.features, [cx, cz], -64, 384, |_, y, _| if y < 64 { stone } else { State::AIR }));
        }
    }
    (g, Structures::new(loaded), city)
}

// vanilla-extra-structures / 启用的结构集 / 混合结构任务保留跨区块的幽匿
#[test]
fn jar_later_template_restores_stone_outside_city() {
    let (g, s, city) = setup(15);
    let index = |id| s.loaded.data.placement_index(id).unwrap();
    assert!(index(CITY) < index(LATER));
    // 换成一层石头的沉船模板。与地形相同也要写，才盖得住先从西边蔓延过来的幽匿。
    let ship = StructureStart {
        structure: LATER.into(), pieces: vec![], chunk: ChunkPos::new(1, 0), terrain_adaptation: TerrainAdjustment::None,
        bounding_box: BoundingBox::new(16, 63, 0, 31, 63, 15),
        coded: Some(CodedPiece::Ship(ShipPiece { template: "minecraft:shipwreck/upsidedown_full", corner: BlockPos::new(16, 0, 0), rotation: Rotation::None, beached: false })),
    };
    let stone = State::by_name("minecraft:stone").unwrap();
    let cells = (16..32).flat_map(|x| (0..16).map(move |z| (BlockPos::new(x, 63, z), stone))).collect();
    s.ships.get(1, 0, || vec![(LATER.into(), Arc::new(Ship { cells, data: vec![], marked: vec![], living: vec![] }))]);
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

// vanilla-extra-structures / 启用的结构集 / 混合结构任务保留跨区块的幽匿
#[test]
fn jar_earlier_treasure_blocks_city_patch_origin() {
    let (g, s, city) = setup(9);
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
