//! 拼图拼接、片的方块、选址、密度、确定性的场景测试。只用测试包（`tests/data/pack`）和自己造的小包，不读官方 jar。
//! 对照数据 `pack.txt`、`beard.txt` 由 `tools/结构导出/Dump.java` 从原版 26.3 导出。

use crate::common;

use ::structure::beardifier::Rigid;
use ::structure::structure::JigsawJunction;
use ::structure::*;
use common::*;
use rayon::prelude::*;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Write;

// ---------- 造小数据包 ----------

/// 一个 NBT 字段的开头：类型、名字。
fn nbt_field(out: &mut Vec<u8>, kind: u8, name: &str) {
    out.push(kind);
    nbt_string(out, name);
}

fn nbt_string(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u16).to_be_bytes());
    out.extend(s.as_bytes());
}

fn nbt_int(out: &mut Vec<u8>, v: i32) {
    out.extend(v.to_be_bytes());
}

/// 列表的开头：元素类型、个数。
fn nbt_list(out: &mut Vec<u8>, name: &str, kind: u8, len: usize) {
    nbt_field(out, 9, name);
    out.push(kind);
    nbt_int(out, len as i32);
}

/// 一个填满的模板，(x, y, z) 处的方块是 `palette[at(x, y, z)]`（只用默认状态）。gzip 的 NBT，根是无名 compound。
fn template_nbt(size: [i32; 3], palette: &[&str], at: impl Fn(i32, i32, i32) -> usize) -> Vec<u8> {
    const INT: u8 = 3;
    const COMPOUND: u8 = 10;
    let mut out = Vec::new();
    nbt_field(&mut out, COMPOUND, "");
    nbt_field(&mut out, INT, "DataVersion");
    nbt_int(&mut out, 5023);
    nbt_list(&mut out, "size", INT, 3);
    size.iter().for_each(|v| nbt_int(&mut out, *v));
    nbt_list(&mut out, "palette", COMPOUND, palette.len());
    for id in palette {
        nbt_field(&mut out, 8, "id");
        nbt_string(&mut out, id);
        out.push(0);
    }
    nbt_list(&mut out, "blocks", COMPOUND, size.iter().product::<i32>() as usize);
    for y in 0..size[1] {
        for x in 0..size[0] {
            for z in 0..size[2] {
                nbt_list(&mut out, "pos", INT, 3);
                [x, y, z].iter().for_each(|v| nbt_int(&mut out, *v));
                nbt_field(&mut out, INT, "state");
                nbt_int(&mut out, at(x, y, z) as i32);
                out.push(0);
            }
        }
    }
    nbt_list(&mut out, "entities", 0, 0);
    out.push(0);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&out).unwrap();
    gz.finish().unwrap()
}

/// 只有空模板池和空处理器列表的包，别的由各个测试加。
fn new_pack(name: &str) -> TempDir {
    let dir = TempDir::new(name);
    dir.write("pack.mcmeta", json!({"pack": {"description": "rmc-test", "min_format": 121, "max_format": 121}}).to_string());
    dir.write("data/minecraft/worldgen/template_pool/empty.json", json!({"elements": [], "fallback": "minecraft:empty"}).to_string());
    dir.write("data/minecraft/worldgen/processor_list/empty.json", json!({"processors": []}).to_string());
    dir
}

/// 只有一个硬性投影的 `single` 元素的模板池。
fn pool_json(template: &str, processors: &str) -> String {
    let element = json!({"element_type": "minecraft:single_pool_element", "location": template, "processors": processors, "projection": "rigid"});
    json!({"fallback": "minecraft:empty", "elements": [{"element": element, "weight": 1}]}).to_string()
}

fn structure_json(start_pool: &str, biomes: serde_json::Value) -> String {
    json!({
        "type": "minecraft:jigsaw", "biomes": biomes, "spawn_overrides": {}, "step": "surface_structures",
        "start_pool": start_pool, "size": 1, "start_height": {"absolute": 0}, "use_expansion_hack": false,
        "max_distance_from_center": 80, "project_start_to_heightmap": "WORLD_SURFACE_WG",
    })
    .to_string()
}

fn load(dirs: &[&TempDir]) -> StructureData {
    StructureData::load(block_table(), dirs.iter().map(|d| Pack::open(&d.0).unwrap()).collect())
}

fn no_warnings(data: &StructureData) {
    assert_eq!(data.warnings(), Vec::<String>::new(), "这个包应该读得干干净净");
}

// ---------- 拼接的公用部分 ----------

/// 真实用法：起点处的群系要在结构的 `biomes` 里。
fn generate(data: &StructureData, id: &str, terrain: &dyn Terrain, seed: i64, chunk: ChunkPos) -> Option<StructureStart> {
    let s = data.structure(id).unwrap_or_else(|| panic!("没有登记结构 {id}"));
    s.generate(data, terrain, seed, chunk, &|b| s.biomes.contains(b))
}

/// 导出用的四个种子加区块。
const CASES: [(i64, ChunkPos); 4] =
    [(0, ChunkPos::new(0, 0)), (1, ChunkPos::new(-7, 13)), (-4172144997902289642, ChunkPos::new(100, -250)), (20261225, ChunkPos::new(31, 31))];

// ---------- 读结构数据 ----------

// 能力 structure-jigsaw / 需求 读结构数据 / 场景 后面的包盖掉前面的
#[test]
fn later_pack_overrides_earlier() {
    let (first, second) = (new_pack("override-1"), new_pack("override-2"));
    for (dir, name) in [(&first, "one"), (&second, "two")] {
        dir.write(&format!("data/t/structure/{name}.nbt"), template_nbt([1, 1, 1], &["minecraft:stone"], |_, _, _| 0));
        dir.write("data/t/worldgen/template_pool/a.json", pool_json(&format!("t:{name}"), "minecraft:empty"));
    }
    let elements = |data: &StructureData| -> Vec<(String, u32)> { data.pool("t:a").unwrap().elements.iter().map(|(e, w)| (e.text(), *w)).collect() };

    let data = load(&[&first, &second]);
    no_warnings(&data);
    assert_eq!(elements(&data), [("single:t:two".to_string(), 1)]);
    // 前一个包里没被盖掉的文件还在
    assert_eq!(data.template_ids(), ["t:one", "t:two"]);

    // 次序反过来，留下的就是另一个
    let data = load(&[&second, &first]);
    no_warnings(&data);
    assert_eq!(elements(&data), [("single:t:one".to_string(), 1)]);
}

// 能力 structure-jigsaw / 需求 读结构数据 / 场景 后面的包盖掉前面的（标签合并和 replace）
#[test]
fn tags_merge_and_replace_across_packs() {
    let (first, second) = (new_pack("tags-1"), new_pack("tags-2"));
    first.write("data/t/structure/one.nbt", template_nbt([1, 1, 1], &["minecraft:stone"], |_, _, _| 0));
    first.write("data/t/worldgen/template_pool/a.json", pool_json("t:one", "minecraft:empty"));
    for tag in ["merged", "replaced"] {
        first.write(&format!("data/t/worldgen/structure/{tag}.json"), structure_json("t:a", json!(format!("#t:{tag}"))));
        first.write(&format!("data/t/tags/worldgen/biome/{tag}.json"), json!({"values": ["minecraft:plains", "minecraft:forest"]}).to_string());
    }
    second.write("data/t/tags/worldgen/biome/merged.json", json!({"values": ["minecraft:desert"]}).to_string());
    second.write("data/t/tags/worldgen/biome/replaced.json", json!({"replace": true, "values": ["minecraft:desert"]}).to_string());

    let biomes = |data: &StructureData, id: &str| -> Vec<String> {
        let set: BTreeSet<String> = data.structure(id).unwrap().biomes.iter().map(|b| b.to_string()).collect();
        set.into_iter().collect()
    };
    let alone = load(&[&first]);
    no_warnings(&alone);
    assert_eq!(biomes(&alone, "t:merged"), ["minecraft:forest", "minecraft:plains"]);
    assert_eq!(biomes(&alone, "t:replaced"), ["minecraft:forest", "minecraft:plains"]);

    let both = load(&[&first, &second]);
    no_warnings(&both);
    assert_eq!(biomes(&both, "t:merged"), ["minecraft:desert", "minecraft:forest", "minecraft:plains"], "没写 replace 的要合并");
    assert_eq!(biomes(&both, "t:replaced"), ["minecraft:desert"], "写了 replace 的要清掉前面的");
}

// 能力 structure-jigsaw / 需求 读结构数据 / 场景 引用不到的模板池
#[test]
fn missing_start_pool_is_warned_and_skipped() {
    let dir = new_pack("missing-pool");
    dir.write("data/t/structure/one.nbt", template_nbt([1, 1, 1], &["minecraft:stone"], |_, _, _| 0));
    dir.write("data/t/worldgen/template_pool/a.json", pool_json("t:one", "minecraft:empty"));
    dir.write("data/t/worldgen/structure/bad.json", structure_json("t:missing", json!([PLAINS])));
    dir.write("data/t/worldgen/structure/good.json", structure_json("t:a", json!([PLAINS])));

    let data = load(&[&dir]);
    let warnings = data.warnings();
    assert_eq!(warnings.len(), 1, "应该正好一条警告：{warnings:?}");
    let text = warnings[0].replace('\\', "/");
    assert!(text.contains("t:missing"), "警告里没有模板池的名字：{text}");
    assert!(text.contains("data/t/worldgen/structure/bad.json"), "警告里没有结构文件的路径：{text}");
    assert!(data.structure("t:bad").is_none());
    assert_eq!(data.structure_ids(), ["t:good"]);
    let start = generate(&data, "t:good", &TestTerrain::Hills, 1, ChunkPos::new(2, 3)).expect("别的结构应该照常");
    assert_eq!(start.pieces.iter().map(|p| p.element.text()).collect::<Vec<_>>(), ["single:t:one"]);
}

// ---------- 拼接 ----------

// 能力 structure-jigsaw / 需求 拼接 / 场景 测试包的各种情形
// 能力 structure-jigsaw / 需求 片的方块 / 场景 和原版放下的一致（测试包的部分）
#[test]
fn test_pack_structures_match_vanilla() {
    let data = pack_data();
    let text = dump("pack.txt");
    let cases = structure_cases(&section(&text, "structures"));

    // 先确认对照数据本身盖得住规格列的每种情形
    let mut pieces_of: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &cases {
        *pieces_of.entry(c.id).or_default() += c.count;
        assert_eq!(c.count, c.pieces.len(), "对照数据里 {} 的明细行数不对", c.id);
    }
    assert_eq!(pieces_of.keys().copied().collect::<Vec<_>>(), data.structure_ids(), "对照数据和测试包的结构应该是同一批");
    assert_eq!(cases.len(), pieces_of.len() * 2 * CASES.len());
    for id in ["alias", "deep", "depth", "distance", "distance_h", "expansion", "features", "padding", "padding_one", "start_jigsaw", "village", "village_empty"] {
        assert!(pieces_of[format!("t:{id}").as_str()] > 0, "t:{id} 在对照数据里一片都没有");
    }
    for element in ["legacy:t:cap|", "list[single:t:shed;single:t:house;empty]|", "feature:minecraft:oak|", "legacy:t:street|"] {
        assert!(cases.iter().any(|c| c.pieces.iter().any(|p| p.starts_with(element))), "对照数据里没有元素 {element}");
    }

    for c in &cases {
        let at = format!("{}，地形 {:?}，种子 {}，区块 {:?}", c.id, c.terrain, c.seed, c.chunk);
        let start = generate(&data, c.id, &c.terrain, c.seed, c.chunk);
        if c.count == 0 {
            assert_eq!(c.bounding_box, "-", "{at}：对照数据没有片却有包围盒");
            if let Some(s) = start {
                panic!("{at}：原版没有结构，这里有 {} 片，第一片 {:?}", s.pieces.len(), s.pieces.first().map(piece_line));
            }
            continue;
        }
        let start = start.unwrap_or_else(|| panic!("{at}：原版有 {} 片，这里没有结构", c.count));
        let world = TestWorld::new(data.blocks(), c.seed);
        let reference = start.reference_pos();
        let mut hash = LineHash::default();
        for (i, p) in start.pieces.iter().enumerate() {
            let line = piece_line(p);
            hash.line(&line);
            let Some(expected) = c.pieces.get(i) else {
                panic!("{at}：原版只有 {} 片，这里有 {} 片，多出来的第一片：{line}", c.count, start.pieces.len());
            };
            // 明细行的最后两栏是方块的行数和哈希。先比片，片对了再比方块，好看出错在哪一步。
            let (blocks_at, _) = expected.rmatch_indices('|').nth(1).unwrap();
            let (expected_piece, expected_blocks) = (&expected[..blocks_at], &expected[blocks_at + 1..]);
            assert!(line == expected_piece, "{at}，第 {i} 片不同\n期望 {expected_piece}\n实际 {line}");
            let blocks = piece_blocks_hash(&data, &world, p, reference, true);
            assert!(blocks == expected_blocks, "{at}，第 {i} 片的方块不同：{line}\n期望 {expected_blocks}\n实际 {blocks}");
        }
        assert_eq!(start.pieces.len(), c.count, "{at}：片数不同，缺的第一片：{}", c.pieces[start.pieces.len().min(c.count - 1)]);
        assert_eq!(box_text(&start.bounding_box), c.bounding_box, "{at}：包围盒不同");
        assert_eq!(hash.text(), c.hash, "{at}：片清单的哈希不同");
        assert_eq!(start.chunk, c.chunk, "{at}：起点区块不同");
    }
    assert_eq!(data.warnings(), Vec::<String>::new(), "拼完、取完方块以后也不该有警告");
}

// 能力 structure-jigsaw / 需求 拼接 / 场景 起点出不来
#[test]
fn starts_that_cannot_be_placed_give_nothing() {
    let data = pack_data();
    for terrain in [TestTerrain::Flat, TestTerrain::Hills] {
        for i in 0..40 {
            let (seed, chunk) = if i < CASES.len() { CASES[i] } else { (i as i64 * 7919, ChunkPos::new(i as i32 * 3 - 50, 17 - i as i32)) };
            // 群系条件恒真，出不来只能是因为起点本身
            let count = |id: &str| data.structure(id).unwrap().generate(&data, &terrain, seed, chunk, &|_| true).map(|s| s.pieces.len());
            for id in ["t:empty_start", "t:bad_jigsaw", "t:bad_padding"] {
                assert_eq!(count(id), None, "{id}，地形 {terrain:?}，种子 {seed}，区块 {chunk:?}：应该没有结构");
            }
            // 同一个起始池、没有这些毛病的结构是有的
            assert!(count("t:depth").is_some_and(|n| n > 0), "t:depth，地形 {terrain:?}，种子 {seed}，区块 {chunk:?}：应该有结构");
        }
    }
}

// 能力 structure-jigsaw / 需求 拼接 / 场景 群系不符
#[test]
fn wrong_biome_gives_nothing() {
    let data = pack_data();
    let s = data.structure("t:desert_only").unwrap();
    for terrain in [TestTerrain::Flat, TestTerrain::Hills] {
        for (seed, chunk) in CASES {
            let at = format!("地形 {terrain:?}，种子 {seed}，区块 {chunk:?}");
            assert!(generate(&data, "t:desert_only", &terrain, seed, chunk).is_none(), "{at}：平原上不该有");
            assert!(s.generate(&data, &terrain, seed, chunk, &|_| true).is_some(), "{at}：不管群系时应该有");
        }
    }
    // 棋盘格一格 8 个区块宽，取每格中间的区块：起点在沙漠里才有
    let (mut with, mut without) = (0, 0);
    for a in -4..4 {
        for b in -4..4 {
            let chunk = ChunkPos::new(a * 8 + 4, b * 8 + 4);
            let desert = (a + b).rem_euclid(4) == 2;
            assert_eq!(generate(&data, "t:desert_only", &Checker, 1, chunk).is_some(), desert, "棋盘格，区块 {chunk:?}，这里{}沙漠", if desert { "是" } else { "不是" });
            *if desert { &mut with } else { &mut without } += 1;
        }
    }
    assert_eq!((with, without), (16, 48));
}

// ---------- 片的方块 ----------

/// 一片在某个范围里的全部内容，每个方块、实体、地物一行，排好序（不去重）。
fn part_lines(data: &StructureData, world: &TestWorld, piece: &PoolElementStructurePiece, reference: BlockPos, bounds: Option<BoundingBox>) -> Vec<String> {
    let mut out = Vec::new();
    for part in piece.parts(data, world, reference, bounds) {
        match part {
            PiecePart::Feature { id, pos } => out.push(format!("地物 {id} {}", pos_text(pos))),
            PiecePart::Template { waterlogging, blocks, entities } => {
                for b in &blocks {
                    assert!(bounds.is_none_or(|bb| bb.contains(b.pos)), "{}：方块 {:?} 在范围 {bounds:?} 以外", piece_line(piece), b.pos);
                    out.push(format!("方块 {waterlogging} {}", block_line(data.blocks(), b, true)));
                }
                for e in &entities {
                    assert!(bounds.is_none_or(|bb| bb.contains(e.block_pos)), "{}：实体 {:?} 在范围 {bounds:?} 以外", piece_line(piece), e.block_pos);
                    out.push(format!("实体 {:?} {} {}", e.pos, pos_text(e.block_pos), compound_text(&e.nbt)));
                }
            }
        }
    }
    out.sort();
    out
}

/// 整片取的和按区块取的合起来比，返回（碰到几个区块，整片的内容）。
fn check_split(at: &str, data: &StructureData, world: &TestWorld, piece: &PoolElementStructurePiece, reference: BlockPos) -> (usize, Vec<String>) {
    let bb = piece.bounding_box;
    assert!(bb.min.y >= -64 && bb.max.y <= 319, "{at}：片超出世界上下界，按区块取本来就会少：{}", piece_line(piece));
    let whole = part_lines(data, world, piece, reference, None);
    let (mut joined, mut chunks) = (Vec::new(), 0);
    for x in bb.min.x >> 4..=bb.max.x >> 4 {
        for z in bb.min.z >> 4..=bb.max.z >> 4 {
            chunks += 1;
            let chunk = BoundingBox::new(x * 16, -64, z * 16, x * 16 + 15, 319, z * 16 + 15);
            joined.extend(part_lines(data, world, piece, reference, Some(chunk)));
        }
    }
    joined.sort();
    if whole != joined {
        let i = whole.iter().zip(&joined).take_while(|(a, b)| a == b).count();
        panic!(
            "{at}：{}\n整片 {} 行，{chunks} 个区块合起来 {} 行，排序后第 {i} 行起不同\n整片 {:?}\n合起来 {:?}",
            piece_line(piece),
            whole.len(),
            joined.len(),
            whole.get(i),
            joined.get(i)
        );
    }
    (chunks, whole)
}

// 能力 structure-jigsaw / 需求 片的方块 / 场景 按区块切开再合起来
#[test]
fn chunk_slices_join_to_the_whole_piece() {
    let data = pack_data();
    let (mut split, mut entities, mut kinds) = (0, 0, BTreeSet::new());
    // 起伏地形上这几个结构都不超出世界上下界
    for id in ["t:village", "t:depth", "t:start_jigsaw"] {
        for (seed, chunk) in CASES {
            let start = generate(&data, id, &TestTerrain::Hills, seed, chunk).unwrap();
            let world = TestWorld::new(data.blocks(), seed);
            for (i, piece) in start.pieces.iter().enumerate() {
                let element = piece.element.text();
                // 这两种在测试包里是贴地投影
                if element == "legacy:t:street" || element == "single:t:shed" {
                    continue;
                }
                let at = format!("{id}，种子 {seed}，区块 {chunk:?}，第 {i} 片");
                let (chunks, whole) = check_split(&at, &data, &world, piece, start.reference_pos());
                assert!(!whole.is_empty(), "{at}：一个方块都没有：{}", piece_line(piece));
                if chunks > 1 {
                    split += 1;
                    kinds.insert(element);
                }
                entities += whole.iter().filter(|l| l.starts_with("实体")).count();
            }
        }
    }
    assert!(split >= 50, "跨区块的片只有 {split} 个，测不出什么");
    assert!(kinds.len() >= 6, "跨区块的元素种类太少：{kinds:?}");
    assert!(entities > 0, "没有带实体的片");
}

// 能力 structure-jigsaw / 需求 片的方块 / 场景 按区块切开再合起来（带 capped 处理器）
#[test]
fn chunk_slices_join_with_capped_processors() {
    const LIMIT: usize = 30;
    let dir = new_pack("capped");
    // 20 格宽，不管怎么转都跨区块；砂砾和石头各一半
    dir.write("data/t/structure/big.nbt", template_nbt([20, 2, 20], &["minecraft:gravel", "minecraft:stone"], |x, y, z| ((x + y + z) % 2) as usize));
    let rule = |from: &str, to: &str| {
        json!({"processor_type": "minecraft:rule", "rules": [{
            "input_predicate": {"predicate_type": "minecraft:block_match", "block": from},
            "location_predicate": {"predicate_type": "minecraft:always_true"},
            "output_state": to,
        }]})
    };
    let capped = |limit: serde_json::Value, delegate: serde_json::Value| json!({"processor_type": "minecraft:capped", "limit": limit, "delegate": delegate});
    dir.write(
        "data/t/worldgen/processor_list/capped.json",
        json!({"processors": [
            {"processor_type": "minecraft:block_rot", "integrity": 0.9},
            capped(json!(LIMIT), rule("minecraft:gravel", "minecraft:suspicious_gravel")),
            capped(json!({"type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 6}), rule("minecraft:stone", "minecraft:infested_stone")),
        ]})
        .to_string(),
    );
    dir.write("data/t/worldgen/template_pool/big.json", pool_json("t:big", "t:capped"));
    dir.write("data/t/worldgen/structure/big.json", structure_json("t:big", json!([PLAINS])));
    let data = load(&[&dir]);
    no_warnings(&data);

    let mut rotations = HashSet::new();
    for seed in 0..16 {
        let chunk = ChunkPos::new(seed as i32 * 5 - 40, 9 - seed as i32);
        let at = format!("t:big，种子 {seed}，区块 {chunk:?}");
        let start = generate(&data, "t:big", &TestTerrain::Hills, seed, chunk).unwrap();
        assert_eq!(start.pieces.len(), 1, "{at}");
        let piece = &start.pieces[0];
        rotations.insert(piece.rotation);
        let world = TestWorld::new(data.blocks(), seed);
        let (chunks, whole) = check_split(&at, &data, &world, piece, start.reference_pos());
        assert!(chunks >= 4, "{at}：只碰到 {chunks} 个区块");
        // 上限管的是整片，不是每个区块
        let count = |id: &str| whole.iter().filter(|l| l.contains(id)).count();
        assert_eq!(count(" minecraft:suspicious_gravel"), LIMIT, "{at}：固定上限的 capped 应该正好改 {LIMIT} 个");
        assert!((2..=6).contains(&count(" minecraft:infested_stone")), "{at}：2～6 的 capped 改了 {} 个", count(" minecraft:infested_stone"));
    }
    assert!(rotations.len() >= 2, "只试到了一种旋转");
}

// ---------- 选址 ----------

/// 区块坐标 −100～99 里的起点，x 外层 z 内层。
fn spread_chunks(data: &StructureData, set: &str, seed: i64) -> Vec<ChunkPos> {
    let state = ChunkGeneratorStructureState::new(data, &TestTerrain::Flat, seed);
    let all = (-100..100).flat_map(|x| (-100..100).map(move |z| ChunkPos::new(x, z)));
    all.filter(|c| state.is_structure_chunk(set, *c)).collect()
}

/// 核对 `spread|集|种子|个数|哈希` 这些行里 `want` 挑中的，返回核对了几行。
fn check_spread(data: &StructureData, want: impl Fn(&str) -> bool) -> usize {
    let text = dump("pack.txt");
    let mut checked = 0;
    for line in section(&text, "placement") {
        let f: Vec<&str> = line.split('|').collect();
        if f[0] != "spread" || !want(f[1]) {
            continue;
        }
        assert_eq!(f.len(), 5, "{line}");
        let mut hash = LineHash::default();
        for c in spread_chunks(data, f[1], f[2].parse().unwrap()) {
            hash.line(&format!("{} {}", c.x, c.z));
        }
        let actual = format!("spread|{}|{}|{}", f[1], f[2], hash.counted());
        assert!(actual == line, "起点区块不同\n期望 {line}\n实际 {actual}");
        checked += 1;
    }
    checked
}

// 能力 structure-jigsaw / 需求 选址 / 场景 随机散布（测试包：四种频率算法、排斥区、两种散布、维度原点）
#[test]
fn spread_placement_matches_vanilla() {
    let data = pack_data();
    assert_eq!(check_spread(&data, |set| set != "t:big_salt"), 27, "应该有 9 个结构集、各 3 个种子");
    let state = ChunkGeneratorStructureState::new(&data, &TestTerrain::Flat, 0);
    assert!(!state.is_structure_chunk("t:no_such_set", ChunkPos::new(0, 0)), "没有的结构集不该有起点");
}

// 能力 structure-jigsaw / 需求 选址 / 场景 超出 int 的 salt
#[test]
fn salt_beyond_int_keeps_low_bits() {
    let data = pack_data();
    assert_eq!(check_spread(&data, |set| set == "t:big_salt"), 3);

    // 直接写成截断后的数，起点要一样
    let file = data_dir().join("pack/data/t/worldgen/structure_set/big_salt.json");
    let mut set: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(set["placement"]["salt"], json!(289841984189i64));
    set["placement"]["salt"] = json!(2079175357);
    let dir = new_pack("salt");
    dir.write("data/t/worldgen/structure_set/big_salt.json", set.to_string());
    let truncated = StructureData::load(block_table(), vec![Pack::open(&data_dir().join("pack")).unwrap(), Pack::open(&dir.0).unwrap()]);
    no_warnings(&truncated);
    for (seed, _) in CASES {
        assert_eq!(spread_chunks(&data, "t:big_salt", seed), spread_chunks(&truncated, "t:big_salt", seed), "种子 {seed}");
    }
}

// 能力 structure-jigsaw / 需求 选址 / 场景 同心环（测试包的结构集）
#[test]
fn ring_placement_matches_vanilla() {
    let data = pack_data();
    let text = dump("pack.txt");
    let mut checked = 0;
    for line in section(&text, "placement") {
        let f: Vec<&str> = line.split('|').collect();
        if f[0] != "rings" {
            continue;
        }
        assert_eq!(f.len(), 5, "{line}");
        let terrain: &dyn Terrain = match f[2] {
            "plains" => &TestTerrain::Flat,
            "checker" => &Checker,
            other => panic!("不认得的群系分布 {other}"),
        };
        let state = ChunkGeneratorStructureState::new(&data, terrain, f[3].parse().unwrap());
        let actual = state.ring_positions(f[1]).unwrap_or_else(|| panic!("{} 应该是同心环", f[1]));
        let expected: Vec<ChunkPos> = f[4].split(' ').map(parse_chunk).collect();
        assert_eq!(expected.len(), 40, "测试包里写的是 40 个");
        for (i, (e, a)) in expected.iter().zip(actual).enumerate() {
            assert_eq!(a, e, "{}，群系 {}，种子 {}，第 {i} 个位置（左边实际，右边期望）", f[1], f[2], f[3]);
        }
        assert_eq!(actual.len(), expected.len(), "{}，群系 {}，种子 {}：个数不同", f[1], f[2], f[3]);
        checked += 1;
    }
    assert_eq!(checked, 6, "应该有两种群系、各 3 个种子");
    let state = ChunkGeneratorStructureState::new(&data, &TestTerrain::Flat, 0);
    assert!(state.ring_positions("t:linear").is_none(), "随机散布的没有环");
}

// 能力 structure-jigsaw / 需求 选址 / 场景 按权重挑结构
#[test]
fn weighted_choice_matches_vanilla() {
    let data = pack_data();
    let weights: Vec<(&str, i32)> = data.structure_set("t:weighted").unwrap().structures.iter().map(|(id, w)| (&**id, *w)).collect();
    assert_eq!(weights, [("t:depth", 1), ("t:desert_only", 2), ("t:village_empty", 3)]);

    let text = dump("pack.txt");
    let rows: Vec<Vec<&str>> = section(&text, "placement").into_iter().filter(|l| l.starts_with("weighted|")).map(|l| l.split('|').collect()).collect();
    assert_eq!(rows.len(), 200);
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for f in &rows {
        assert_eq!(f.len(), 5, "{f:?}");
        let chunk = parse_chunk(f[3]);
        let state = ChunkGeneratorStructureState::new(&data, &TestTerrain::Hills, f[2].parse().unwrap());
        assert!(state.is_structure_chunk(f[1], chunk), "{}，种子 {}，区块 {chunk:?} 应该是起点", f[1], f[2]);
        let got = state.create_structure(f[1], chunk);
        let id = got.as_ref().map_or("-", |(id, _)| &**id);
        assert_eq!(id, f[4], "{}，种子 {}，区块 {chunk:?}：挑中的不同（左边实际，右边期望）", f[1], f[2]);
        if let Some((id, start)) = &got {
            assert!(!start.pieces.is_empty() && start.chunk == chunk, "{id}，区块 {chunk:?}：起点不对");
            *seen.entry(id.to_string()).or_default() += 1;
        }
    }
    assert!(!seen.contains_key("t:desert_only"), "群系不符的不该出现：{seen:?}");
    assert!(seen.contains_key("t:depth") && seen.contains_key("t:village_empty"), "另外两个都该出现过：{seen:?}");

    // 不是起点区块的什么都没有
    let state = ChunkGeneratorStructureState::new(&data, &TestTerrain::Hills, 1);
    let other = (0..60).map(|z| ChunkPos::new(0, z)).find(|c| !state.is_structure_chunk("t:weighted", *c)).unwrap();
    assert!(state.create_structure("t:weighted", other).is_none(), "区块 {other:?} 不是起点");
}

// ---------- 改地形的密度 ----------

// 能力 structure-jigsaw / 需求 改地形的密度 / 场景 四种方式
#[test]
fn beardifier_matches_vanilla_bit_for_bit() {
    let text = dump("beard.txt");
    let mut expected = text.lines();
    let b = BoundingBox::new(3, 64, 5, 13, 72, 12);
    let junctions = vec![
        JigsawJunction { source_x: 14, source_ground_y: 65, source_z: 8, delta_y: 0, dest_projection: Projection::Rigid },
        JigsawJunction { source_x: -2, source_ground_y: 60, source_z: 20, delta_y: 1, dest_projection: Projection::TerrainMatching },
    ];
    assert_eq!(TerrainAdjustment::ALL.map(|a| a.name()), ["none", "bury", "beard_thin", "beard_box", "encapsulate"]);
    for adjustment in TerrainAdjustment::ALL {
        for delta in [1, 4] {
            let rigid = Rigid { bounding_box: b, terrain_adjustment: adjustment, ground_level_delta: delta };
            let beard = Beardifier::new(vec![rigid], junctions.clone(), Some(b.inflated_by(24)));
            // 加 0 消掉负零，和导出程序一样
            let bits = |x: i32, y: i32, z: i32| format!("{:08x}", (beard.sample(x, y, z) + 0.0).to_bits());
            for y in b.min.y - 14..=b.max.y + 14 {
                let mut hash = LineHash::default();
                for x in b.min.x - 14..=b.max.x + 14 {
                    for z in b.min.z - 14..=b.max.z + 14 {
                        hash.line(&bits(x, y, z));
                    }
                }
                let few: Vec<String> = (0..6).map(|i| bits(2 * i, y, 3 + 3 * i)).collect();
                let actual = format!("{}|{delta}|{y}|{}|{}", adjustment.name(), few.join(" "), hash.text());
                let line = expected.next().expect("对照数据的行数不够");
                assert!(actual == line, "方式 {}，高差 {delta}，y = {y} 这一层不同\n期望 {line}\n实际 {actual}", adjustment.name());
            }
        }
    }
    assert_eq!(expected.next(), None, "对照数据还有没核对的行");
}

// ---------- 确定性 ----------

// 能力 structure-jigsaw / 需求 确定性 / 场景 线程数和次序
#[test]
fn results_do_not_depend_on_threads_or_order() {
    const IDS: [&str; 5] = ["t:village", "t:depth", "t:village_empty", "t:features", "t:start_jigsaw"];
    const STARTS: usize = 200;
    // 第 i 个起点：结构、地形、种子、区块都由 i 定
    let start_of = |i: usize| {
        let terrain = if i / IDS.len() % 2 == 0 { TestTerrain::Flat } else { TestTerrain::Hills };
        let seed = (i as i64).wrapping_mul(0x5851_F42D_4C95_7F2D);
        (IDS[i % IDS.len()], terrain, seed, ChunkPos::new(i as i32 * 37 % 201 - 100, i as i32 * 53 % 173 - 86))
    };
    // 每片一行：片的内容加方块的哈希。没有结构的是空的。
    let compute = |data: &StructureData, i: usize| -> Vec<String> {
        let (id, terrain, seed, chunk) = start_of(i);
        let Some(start) = generate(data, id, &terrain, seed, chunk) else { return Vec::new() };
        let world = TestWorld::new(data.blocks(), seed);
        start.pieces.iter().map(|p| format!("{}|{}", piece_line(p), piece_blocks_hash(data, &world, p, start.reference_pos(), true))).collect()
    };

    let mut first: Option<Vec<Vec<String>>> = None;
    for threads in [1, 2, 8] {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        for reversed in [false, true] {
            // 每遍重新加载：模板和旋转是用到才读的，留着上一遍的缓存就看不出次序的影响
            let data = pack_data();
            let mut order: Vec<usize> = (0..STARTS).collect();
            if reversed {
                order.reverse();
            }
            let mut got: Vec<(usize, Vec<String>)> = pool.install(|| order.par_iter().with_max_len(1).map(|&i| (i, compute(&data, i))).collect());
            got.sort_by_key(|(i, _)| *i);
            let got: Vec<Vec<String>> = got.into_iter().map(|(_, lines)| lines).collect();
            assert_eq!(got.len(), STARTS);
            let Some(first) = &first else {
                let present = got.iter().filter(|l| !l.is_empty()).count();
                assert!(present >= 150, "200 个起点里只有 {present} 个有结构");
                first = Some(got);
                continue;
            };
            for (i, (expected, actual)) in first.iter().zip(&got).enumerate() {
                let at = format!("{threads} 个线程，{}序，第 {i} 个起点 {:?}", if reversed { "倒" } else { "正" }, start_of(i));
                for (n, (e, a)) in expected.iter().zip(actual).enumerate() {
                    assert!(e == a, "{at}，第 {n} 片和 1 个线程正序算的不同\n期望 {e}\n实际 {a}");
                }
                assert_eq!(actual.len(), expected.len(), "{at}：片数不同");
            }
        }
    }
}

// ---------- 接进世界生成和命令要用的入口（terrain-structures） ----------

/// 有模板 `t:one`、模板池 `t:a` 的小包。
fn base_pack(name: &str) -> TempDir {
    let dir = new_pack(name);
    dir.write("data/t/structure/one.nbt", template_nbt([1, 1, 1], &["minecraft:stone"], |_, _, _| 0));
    dir.write("data/t/worldgen/template_pool/a.json", pool_json("t:one", "minecraft:empty"));
    dir
}

/// 起始池是 `t:a` 的拼图式结构，写到 `id`。
fn write_structure(dir: &TempDir, id: &str) {
    let (namespace, path) = id.split_once(':').unwrap();
    dir.write(&format!("data/{namespace}/worldgen/structure/{path}.json"), structure_json("t:a", json!([PLAINS])));
}

/// 类型不是拼图式的结构（原版写死在代码里的那些）。
fn write_other_structure(dir: &TempDir, id: &str) {
    let (namespace, path) = id.split_once(':').unwrap();
    let v = json!({"type": "minecraft:fortress", "biomes": [PLAINS], "spawn_overrides": {}, "step": "underground_decoration"});
    dir.write(&format!("data/{namespace}/worldgen/structure/{path}.json"), v.to_string());
}

fn write_set(dir: &TempDir, id: &str, structures: &[&str]) {
    let (namespace, path) = id.split_once(':').unwrap();
    let entries: Vec<serde_json::Value> = structures.iter().map(|s| json!({"structure": s, "weight": 1})).collect();
    let v = json!({"structures": entries, "placement": {"type": "minecraft:random_spread", "spacing": 8, "separation": 3, "salt": 7}});
    dir.write(&format!("data/{namespace}/worldgen/structure_set/{path}.json"), v.to_string());
}

// 原版注册表的次序：先比文件路径（带 .json），再比命名空间（ResourceManagerRegistryLoadTask、Identifier.compareTo）
#[test]
fn ids_come_in_vanilla_registry_order() {
    use ::structure::registry::registry_order;
    use std::cmp::Ordering::*;
    assert_eq!(registry_order("b:alpha", "a:beta"), Less, "先比路径");
    assert_eq!(registry_order("b:alpha", "a:alpha"), Greater, "路径一样再比命名空间");
    assert_eq!(registry_order("a:alpha-x", "a:alpha"), Less, "比的是文件名：alpha-x.json 在 alpha.json 前面");
    assert_eq!(registry_order("a:alpha", "a:alpha/deep"), Less);
    assert_eq!(registry_order("a:alpha", "a:alpha"), Equal);

    let dir = base_pack("order");
    for id in ["b:alpha", "a:beta", "a:alpha", "a:alpha-x", "a:alpha/deep"] {
        write_structure(&dir, id);
    }
    write_other_structure(&dir, "a:fort");
    write_set(&dir, "b:s", &["a:alpha"]);
    write_set(&dir, "a:t", &["a:fort", "b:alpha"]);
    write_set(&dir, "a:s", &["a:alpha", "a:beta"]);
    let data = load(&[&dir]);
    no_warnings(&data);
    assert_eq!(data.all_structure_ids(), ["a:alpha-x", "a:alpha", "b:alpha", "a:alpha/deep", "a:beta", "a:fort"]);
    assert_eq!(data.structure_ids(), ["a:alpha-x", "a:alpha", "b:alpha", "a:alpha/deep", "a:beta"], "不是拼图式的不在这份清单里");
    assert!(data.structure("a:fort").is_none());
    assert_eq!(data.structure_set_ids(), ["a:s", "b:s", "a:t"]);
    assert_eq!(data.sets_placing("a:alpha"), ["a:s", "b:s"]);
    assert_eq!(data.sets_placing("a:fort"), ["a:t"]);
    assert_eq!(data.sets_placing("b:alpha"), ["a:t"]);
    assert_eq!(data.sets_placing("a:alpha/deep"), Vec::<&str>::new());
    let state = ChunkGeneratorStructureState::new(&data, &TestTerrain::Flat, 1);
    assert_eq!(state.sets_placing("a:beta"), ["a:s"]);
}

// 结构、结构集生效的那份定义来自第几个包
#[test]
fn sources_name_the_pack_that_won() {
    let (first, second) = (base_pack("source-1"), new_pack("source-2"));
    for id in ["t:x", "t:y"] {
        write_structure(&first, id);
    }
    write_other_structure(&first, "t:fort");
    write_set(&first, "t:s1", &["t:x"]);
    write_set(&first, "t:s2", &["t:y"]);
    write_structure(&second, "t:y");
    write_structure(&second, "t:z");
    write_set(&second, "t:s2", &["t:z", "t:fort"]);

    let data = load(&[&first, &second]);
    no_warnings(&data);
    let sources = |ids: &[&str]| ids.iter().map(|id| data.structure_source(id)).collect::<Vec<_>>();
    assert_eq!(sources(&["t:x", "t:y", "t:z", "t:fort", "t:none"]), [Some(0), Some(1), Some(1), Some(0), None]);
    assert_eq!([data.structure_set_source("t:s1"), data.structure_set_source("t:s2"), data.structure_set_source("t:none")], [Some(0), Some(1), None]);
    assert_eq!(data.sets_placing("t:z"), ["t:s2"], "后面的包盖掉了前面的 t:s2");
    assert_eq!(data.sets_placing("t:y"), Vec::<&str>::new());

    let alone = load(&[&first]);
    assert_eq!([alone.structure_source("t:y"), alone.structure_source("t:z"), alone.structure_set_source("t:s2")], [Some(0), None, Some(0)]);
}

// 结构标签：#引用、required: false、跨包合并和 replace，做法同方块、群系标签
#[test]
fn structure_tags_expand_like_other_tags() {
    let (first, second) = (base_pack("stag-1"), new_pack("stag-2"));
    for id in ["t:x", "t:y"] {
        write_structure(&first, id);
    }
    write_other_structure(&first, "t:fort");
    let tag = |dir: &TempDir, name: &str, v: serde_json::Value| dir.write(&format!("data/t/tags/worldgen/structure/{name}.json"), v.to_string());
    tag(&first, "group", json!({"values": ["t:x", "#t:sub/inner", {"id": "t:missing", "required": false}, {"id": "#t:no_tag", "required": false}, "t:x"]}));
    tag(&first, "sub/inner", json!({"values": ["t:fort", "t:y"]}));
    tag(&first, "merged", json!({"values": ["t:x"]}));
    tag(&first, "replaced", json!({"values": ["t:x"]}));
    tag(&second, "merged", json!({"values": ["t:y"]}));
    tag(&second, "replaced", json!({"replace": true, "values": ["t:y"]}));

    let data = load(&[&first, &second]);
    no_warnings(&data);
    let ids = |name: &str| data.structure_tag(name).map(|t| t.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(ids("t:group").unwrap(), ["t:x", "t:fort", "t:y"], "次序照文件，重复的只留第一个");
    assert_eq!(ids("t:sub/inner").unwrap(), ["t:fort", "t:y"]);
    assert_eq!(ids("t:merged").unwrap(), ["t:x", "t:y"], "没写 replace 的要合并");
    assert_eq!(ids("t:replaced").unwrap(), ["t:y"], "写了 replace 的要清掉前面的");
    assert_eq!(ids("t:none"), None);
    assert_eq!(data.structure_tag_ids(), ["t:group", "t:merged", "t:replaced", "t:sub/inner"]);

    // 必需的条目不存在：去掉那一条，写警告
    tag(&second, "broken", json!({"values": ["t:x", "t:gone"]}));
    let data = load(&[&first, &second]);
    let warnings = data.warnings();
    assert_eq!(warnings.len(), 1, "应该正好一条警告：{warnings:?}");
    assert!(warnings[0].contains("t:broken") && warnings[0].contains("t:gone"), "{warnings:?}");
    assert_eq!(data.structure_tag("t:broken").unwrap().iter().map(|s| &**s).collect::<Vec<_>>(), ["t:x"]);
}

// 结构的 step：GenerationStep.Decoration 的次序，原版里必填
#[test]
fn structure_step_follows_vanilla_enum() {
    assert_eq!(GENERATION_STEPS.len(), 11);
    assert_eq!(pack_data().structure("t:village").unwrap().step, 4, "surface_structures 是第 4 个");

    let dir = base_pack("step");
    let with_step = |name: &str, step: Option<&str>| {
        let mut v: serde_json::Value = serde_json::from_str(&structure_json("t:a", json!([PLAINS]))).unwrap();
        match step {
            Some(step) => v["step"] = json!(step),
            None => drop(v.as_object_mut().unwrap().remove("step")),
        }
        dir.write(&format!("data/t/worldgen/structure/{name}.json"), v.to_string());
    };
    for (i, step) in GENERATION_STEPS.iter().enumerate() {
        with_step(&format!("step{i}"), Some(step));
    }
    with_step("first", Some("raw_generation"));
    with_step("strongholds", Some("strongholds"));
    with_step("last", Some("top_layer_modification"));
    with_step("no_step", None);
    with_step("bad_step", Some("minecraft:surface_structures"));
    let data = load(&[&dir]);
    for i in 0..GENERATION_STEPS.len() {
        assert_eq!(data.structure(&format!("t:step{i}")).unwrap().step as usize, i);
    }
    let step = |id: &str| data.structure(id).unwrap().step;
    assert_eq!([step("t:first"), step("t:strongholds"), step("t:last")], [0, 5, 10]);
    assert_eq!(&*data.structure("t:last").unwrap().id, "t:last");
    assert!(data.structure("t:no_step").is_none() && data.structure("t:bad_step").is_none(), "没写、写错 step 的结构要跳过");
    let warnings = data.warnings();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("t:no_step") && w.contains("step")), "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("t:bad_step")), "{warnings:?}");
    assert!(!data.all_structure_ids().contains(&"t:no_step"));
}

// 维度原点（ChunkGenerator.getOrigin，单位是区块）只管 dimension_origin 这种选址
#[test]
fn dimension_origin_follows_the_given_origin() {
    let data = pack_data();
    let starts = |state: &ChunkGeneratorStructureState, set: &str| -> Vec<ChunkPos> {
        (-6..6).flat_map(|x| (-6..6).map(move |z| ChunkPos::new(x, z))).filter(|c| state.is_structure_chunk(set, *c)).collect()
    };
    let default = ChunkGeneratorStructureState::new(&data, &Checker, 9);
    let moved = ChunkGeneratorStructureState::with_origin(&data, &Checker, 9, ChunkPos::new(3, -2));
    assert_eq!((default.origin(), moved.origin()), (ChunkPos::new(0, 0), ChunkPos::new(3, -2)));
    assert_eq!(starts(&default, "t:origin"), [ChunkPos::new(0, 0)]);
    assert_eq!(starts(&moved, "t:origin"), [ChunkPos::new(3, -2)]);
    // 别的选址不跟着原点走（26.3 的同心环没有用到原点）
    assert_eq!(starts(&default, "t:linear"), starts(&moved, "t:linear"));
    assert_eq!(default.ring_positions("t:rings"), moved.ring_positions("t:rings"));
    assert!(!default.ring_positions("t:rings").unwrap().is_empty());
}

// /locate 要用的查询：格子里的候选区块、选址参数
#[test]
fn locate_queries_agree_with_structure_chunks() {
    let data = pack_data();
    for seed in [0, 1, -7] {
        let state = ChunkGeneratorStructureState::new(&data, &TestTerrain::Flat, seed);
        // 频率是 1、没有排斥区的结构集：格子里的候选区块就是那一格唯一的起点
        for (set, spacing) in [("t:linear", 8), ("t:triangular", 9)] {
            for x in -40..40 {
                for z in -40..40 {
                    let c = ChunkPos::new(x, z);
                    let candidate = state.potential_structure_chunk(set, c).unwrap();
                    assert_eq!((candidate.x.div_euclid(spacing), candidate.z.div_euclid(spacing)), (x.div_euclid(spacing), z.div_euclid(spacing)), "{set} {c:?}");
                    assert_eq!(state.is_structure_chunk(set, c), candidate == c, "{set} {c:?}");
                    assert_eq!(state.spread_chunk(set, x.div_euclid(spacing), z.div_euclid(spacing)), Some(candidate));
                }
            }
        }
        // 有频率、有排斥区的：起点一定是候选区块，候选区块不一定是起点
        for set in ["t:freq_default", "t:exclusion"] {
            let (mut starts, mut candidates) = (0, 0);
            for x in -40..40 {
                for z in -40..40 {
                    let c = ChunkPos::new(x, z);
                    let is_candidate = state.potential_structure_chunk(set, c) == Some(c);
                    candidates += is_candidate as usize;
                    if state.is_structure_chunk(set, c) {
                        assert!(is_candidate, "{set} {c:?}");
                        starts += 1;
                    }
                }
            }
            assert!(0 < starts && starts < candidates, "{set}：{starts} 个起点、{candidates} 个候选");
        }
        for set in ["t:rings", "t:origin", "t:no_such_set"] {
            assert_eq!(state.spread_chunk(set, 0, 0), None);
            assert_eq!(state.potential_structure_chunk(set, ChunkPos::new(0, 0)), None);
        }
    }

    let state = ChunkGeneratorStructureState::new(&data, &TestTerrain::Flat, 0);
    assert!(state.placement("t:no_such_set").is_none());
    let StructurePlacement::RandomSpread { common, spacing, separation, triangular } = state.placement("t:triangular").unwrap() else { panic!("t:triangular 应该是随机散布") };
    assert_eq!((*spacing, *separation, *triangular, common.locate_offset, common.salt(), common.frequency()), (9, 2, true, [8, 0, 8], 77, 1.0));
    assert_eq!(common.exclusion_zone(), None);
    let placement = state.placement("t:triangular").unwrap();
    assert_eq!(placement.locate_pos(ChunkPos::new(-3, 5)), BlockPos::new(-40, 0, 88));
    let exclusion = state.placement("t:exclusion").unwrap();
    assert_eq!(exclusion.exclusion_zone(), Some(("t:linear", 3)));
    assert_eq!(exclusion.locate_pos(ChunkPos::new(-3, 5)), BlockPos::new(-48, 0, 80));
    assert_eq!(state.placement("t:freq_default").unwrap().common().unwrap().frequency(), 0.35);
    assert!(matches!(state.placement("t:rings"), Some(StructurePlacement::ConcentricRings { .. })));
    let origin = state.placement("t:origin").unwrap();
    assert!(matches!(origin, StructurePlacement::DimensionOrigin));
    assert_eq!(origin.locate_pos(ChunkPos::new(1, 1)), BlockPos::new(16, 0, 16));
}

// 起点自己带着结构的 id
#[test]
fn starts_carry_their_structure_id() {
    let data = pack_data();
    let start = (0..50).find_map(|seed| generate(&data, "t:village", &TestTerrain::Hills, seed, ChunkPos::new(2, 3))).expect("50 个种子里应该有能生成的");
    assert_eq!(&*start.structure, "t:village");

    let state = ChunkGeneratorStructureState::new(&data, &TestTerrain::Hills, 5);
    let mut made = 0;
    for gx in -5..5 {
        for gz in -5..5 {
            let chunk = state.spread_chunk("t:weighted", gx, gz).unwrap();
            if let Some((name, start)) = state.create_structure("t:weighted", chunk) {
                assert_eq!(name, start.structure);
                assert_eq!(start.chunk, chunk);
                made += 1;
            }
        }
    }
    assert!(made > 0, "100 个起点一个结构都没生成");
}

/// 模板第一个调色板里名字是 `name` 的拼图方块在模板里的位置。
fn jigsaw_named(data: &StructureData, template: &str, name: &str) -> BlockPos {
    let t = data.template(template).unwrap();
    let named = |b: &&StructureBlockInfo| b.nbt.as_ref().is_some_and(|n| n.get("name").and_then(|t| t.as_str()) == Some(name));
    t.palettes[0].iter().find(named).unwrap_or_else(|| panic!("{template} 里没有叫 {name} 的接口")).pos
}

// /place jigsaw：JigsawPlacement.generateJigsaw
#[test]
fn generate_jigsaw_anchors_the_named_jigsaw() {
    let data = pack_data();
    let terrain = TestTerrain::Hills;
    let position = BlockPos::new(37, 90, -21);
    let (mut found, mut most) = (0, 0);
    for seed in 0..40 {
        // 池里有空元素，挑中它时原版也是失败
        let Some(start) = generate_jigsaw(&data, &terrain, seed, "t:towers", "t:bottom", 3, position) else { continue };
        found += 1;
        most = most.max(start.pieces.len());
        assert_eq!((&*start.structure, start.chunk, start.terrain_adaptation), ("", ChunkPos::new(2, -2), TerrainAdjustment::None));
        let center = &start.pieces[0];
        let text = center.element.text();
        let template = text.strip_prefix("single:").unwrap_or_else(|| panic!("中心片是 {text}"));
        // 接口对在 position 上；整片照 JigsawPlacement.addPieces 往下挪一格（地面高差 1）
        let anchor = jigsaw_named(&data, template, "t:bottom").rotate(center.rotation).add(center.position);
        assert_eq!(anchor, BlockPos::new(position.x, position.y - 1, position.z), "种子 {seed}，中心片 {}", piece_line(center));
        let bounds = start.pieces.iter().map(|p| p.bounding_box).reduce(|a, b| a.union(&b)).unwrap();
        assert_eq!(start.bounding_box, bounds, "不改地形，范围不往外扩");

        let lines = |s: &StructureStart| s.pieces.iter().map(piece_line).collect::<Vec<_>>();
        let again = generate_jigsaw(&data, &terrain, seed, "t:towers", "t:bottom", 3, position).unwrap();
        assert_eq!(lines(&again), lines(&start), "同样的参数要给同样的结果");
        let shallow = generate_jigsaw(&data, &terrain, seed, "t:towers", "t:bottom", 1, position).unwrap();
        assert!(shallow.pieces.len() <= start.pieces.len().min(2), "深度 1 最多接一层：{:?}", lines(&shallow));
        assert_eq!((shallow.pieces[0].position, shallow.pieces[0].rotation), (center.position, center.rotation));
        // 片的方块用 position 当参照点取，拼图方块已经换掉
        let world = TestWorld::new(data.blocks(), seed);
        let jigsaw = data.blocks().block("minecraft:jigsaw").unwrap();
        for piece in &start.pieces {
            for part in piece.parts(&data, &world, position, None) {
                let PiecePart::Template { blocks, .. } = part else { panic!("塔里没有地物") };
                assert!(!blocks.is_empty());
                assert!(blocks.iter().all(|b| data.blocks().block_of(b.state) != jigsaw));
            }
        }
    }
    assert!(found >= 20, "40 个种子里只有 {found} 个拼出来了");
    assert!(most >= 2, "没有一个种子接出第二片");

    assert!(generate_jigsaw(&data, &terrain, 1, "t:no_such_pool", "t:bottom", 3, position).is_none(), "没有的池");
    assert!((0..40).all(|seed| generate_jigsaw(&data, &terrain, seed, "t:towers", "t:no_such_name", 3, position).is_none()), "中心片里没有这个名字的接口");
    assert!(generate_jigsaw(&data, &terrain, 1, "T:Towers", "t:bottom", 3, position).is_none(), "不合法的 id");
}

// /place template：StructureTemplate.placeInWorld 在 PlaceCommand.placeTemplate 里的用法
#[test]
fn place_template_matches_the_piece_path() {
    let extra = new_pack("place-template");
    extra.write("data/x/worldgen/template_pool/only.json", pool_json("t:house", "minecraft:empty"));
    extra.write("data/x/worldgen/structure/s.json", structure_json("x:only", json!([PLAINS])));
    extra.write("data/x/structure/nothing.nbt", template_nbt([0, 0, 0], &["minecraft:stone"], |_, _, _| 0));
    let data = StructureData::load(block_table(), vec![Pack::open(&data_dir().join("pack")).unwrap(), Pack::open(&extra.0).unwrap()]);
    no_warnings(&data);

    // 找一个中心片转了 90° 的起点，拿它和命令这条路比
    let (seed, start) = (0..200)
        .find_map(|seed| generate(&data, "x:s", &TestTerrain::Hills, seed, ChunkPos::new(1, -4)).filter(|s| s.pieces[0].rotation == Rotation::Clockwise90).map(|s| (seed, s)))
        .expect("200 个种子里应该有转 90° 的");
    let piece = &start.pieces[0];
    let world = TestWorld::new(data.blocks(), seed);
    let parts = piece.parts(&data, &world, start.reference_pos(), None);
    let [PiecePart::Template { blocks: want, entities: want_entities, .. }] = &parts[..] else { panic!("应该正好一个模板：{parts:?}") };
    let placed = place_template(&data, &world, "t:house", piece.position, Rotation::Clockwise90, 1.0, 0).unwrap();
    assert!(placed.placed);
    assert_eq!(placed.blocks.len(), want.len());
    // 片那条路把拼图方块换成 final_state；命令这条路没有处理器，原样给出。别的方块逐个相同，次序也相同
    let jigsaw = data.blocks().block("minecraft:jigsaw").unwrap();
    let mut jigsaws = 0;
    for (got, want) in placed.blocks.iter().zip(want) {
        if data.blocks().block_of(got.state) == jigsaw {
            jigsaws += 1;
            assert_eq!(got.pos, want.pos);
            assert!(got.nbt.is_some() && data.blocks().block_of(want.state) != jigsaw);
        } else {
            assert_eq!(got, want);
        }
    }
    assert_eq!(jigsaws, 1, "t:house 有一个接口");
    assert_eq!(placed.entities, *want_entities);
    assert_eq!(placed.entities.len(), 1, "t:house 里有一头牛");
    // integrity 是 1 时不看种子
    assert_eq!(place_template(&data, &world, "t:house", piece.position, Rotation::Clockwise90, 1.0, 77), Some(placed));

    let size = data.template("t:street").unwrap().size;
    assert_ne!(size.x, size.z, "测试要一个不是正方形的模板");
    assert_eq!(template_size(&data, "t:street", Rotation::None), Some((size.x, size.y, size.z)));
    assert_eq!(template_size(&data, "street", Rotation::Clockwise180), None, "没写命名空间的是 minecraft:street");
    assert_eq!(template_size(&data, "t:street", Rotation::Clockwise180), Some((size.x, size.y, size.z)));
    assert_eq!(template_size(&data, "t:street", Rotation::Clockwise90), Some((size.z, size.y, size.x)));
    assert_eq!(template_size(&data, "t:street", Rotation::Counterclockwise90), Some((size.z, size.y, size.x)));
    assert_eq!(template_size(&data, "t:no_such_template", Rotation::None), None);
    assert!(place_template(&data, &world, "t:no_such_template", BlockPos::ZERO, Rotation::None, 1.0, 0).is_none());
    // 没有方块也没有实体的模板：原版 placeInWorld 返回 false
    let nothing = place_template(&data, &world, "x:nothing", BlockPos::ZERO, Rotation::None, 1.0, 0).unwrap();
    assert_eq!(nothing, PlacedTemplate { placed: false, blocks: Vec::new(), entities: Vec::new() });
}

// /place template 的 integrity：BlockRotProcessor 和调色板共用 StructureBlockEntity.createRandom(seed) 那一个随机数
#[test]
fn place_template_integrity_shares_one_random() {
    use ::structure::random::LegacyRandom;
    let data = pack_data();
    let world = TestWorld::new(data.blocks(), 0);
    let pos = BlockPos::new(-13, 70, 200);
    let place = |id: &str, integrity: f32, seed: i64| place_template(&data, &world, id, pos, Rotation::Counterclockwise90, integrity, seed).unwrap();

    let all = place("t:proc", 1.0, 0).blocks;
    assert_eq!(all.len(), 9 * 8 * 9);
    // 没有默认的处理器：空气、结构空位、结构方块、拼图方块都原样在
    for id in ["air", "structure_void", "structure_block", "jigsaw"] {
        let block = data.blocks().block(&format!("minecraft:{id}")).unwrap();
        assert!(all.iter().any(|b| data.blocks().block_of(b.state) == block), "{id} 不见了");
    }
    let half = place("t:proc", 0.5, 12345);
    assert!(half.placed);
    assert_eq!(half, place("t:proc", 0.5, 12345), "同一个种子两次结果要相同");
    let kept = half.blocks.len();
    assert!(kept * 10 >= all.len() * 3 && kept * 10 <= all.len() * 7, "integrity 0.5 留下了 {kept} / {}", all.len());
    assert_ne!(half, place("t:proc", 0.5, 54321), "换一个种子结果应该不同");
    // 抽数的次序：先抽调色板（只有一个也抽），再照模板的次序每个方块抽一次
    let mut random = LegacyRandom::new(12345);
    random.next_int_bound(1);
    let want: Vec<StructureBlockInfo> = all.iter().filter(|_| random.next_float() <= 0.5).cloned().collect();
    assert_eq!(half.blocks, want);
    assert_eq!(place("t:proc", 0.0, 3).blocks.len(), 0, "integrity 0 一个都不留（抽到正好 0.0 的除外）");
    assert!(place("t:proc", 0.0, 3).placed, "全去掉了也算放了");

    // 三个调色板的模板：integrity < 1 时调色板由种子定，不由位置定
    let template = data.template("t:two_palettes").unwrap();
    assert_eq!(template.palettes.len(), 3);
    let mut seen = HashSet::new();
    for seed in 1..=20 {
        let palette = LegacyRandom::new(seed).next_int_bound(3) as usize;
        seen.insert(palette);
        let got = place_template(&data, &world, "t:two_palettes", pos, Rotation::None, 0.75, seed).unwrap().blocks;
        assert!(!got.is_empty());
        let from = &template.palettes[palette];
        assert!(got.iter().all(|b| from.iter().any(|t| t.pos.add(pos) == b.pos && t.state == b.state)), "种子 {seed} 应该用第 {palette} 个调色板");
    }
    assert!(seen.len() >= 2, "20 个种子只抽到一个调色板");
    let by_position = place_template(&data, &world, "t:two_palettes", pos, Rotation::None, 1.0, 1).unwrap();
    assert_eq!(by_position, place_template(&data, &world, "t:two_palettes", pos, Rotation::None, 1.0, 2).unwrap(), "integrity 是 1 时调色板按位置挑");
}
