//! vanilla-extra-structures / 启用的结构集。和 26.3 的 starts.txt、blocks.txt、city.txt、loot.txt 对照。
//! 用装了模组的登记处，不能在测试里补启用结构集。导出用种子 12345，关群系地物，结构自己的地物照放。

use crate::exploration_maps_jar::{assert_mark, roll};
use crate::jar_coded_structures::{CHUNKS, engine_loot, exported, vanilla_loot};
use crate::jar_villages::{Chunk, Engine, Tally, int, rows, to_engine};
use crate::vanilla_extra::setup;
use crate::villages_jar::{JAR, build, spread};
use modtest::commandhost::{CommandGame, text};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;
use world::BlockId;
use world::generated::Generated;
use world::generator::{GeneratorContext, Registry, installed};
use world::terrain_gen::Terrain;

const CAMP: &str = "minecraft:abandoned_camp_";
const CITY: &str = "minecraft:ancient_city";
type Coord = (i32, i32);

static TERRAIN: LazyLock<Terrain> = LazyLock::new(fresh);

fn fresh() -> Terrain {
    setup();
    let r = installed();
    let p = r.preset("minecraft:normal").unwrap();
    let mut stem = p.overworld.clone();
    stem.settings["features"] = serde_json::json!(false);
    let settings = stem.settings.clone();
    let ctx = GeneratorContext {
        seed: 12345,
        settings: &settings,
        dimension: &p.overworld.dimension,
        jar: Some(&JAR),
        bare: &[],
        generated: &Generated::default(),
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    r.create(p.id, stem, &ctx).expect("用装了模组的登记处建地形")
}

// vanilla-extra-structures / 启用的结构集 / 五个结构集
#[test]
fn five_sets() {
    setup();
    let t = build(&installed());
    let mut names = t.structure_sets();
    names.sort();
    assert_eq!(names, ["minecraft:abandoned_camp", "minecraft:ancient_cities", "minecraft:buried_treasures", "minecraft:shipwrecks", "minecraft:villages"]);
    assert_eq!(t.structure_data().unwrap().warnings(), Vec::<String>::new());
    let plain = build(&Registry::builtin());
    assert!(plain.structure_sets().is_empty() && plain.structure_data().is_none());
}

struct Start {
    name: String,
    chunks: BTreeSet<Coord>,
}

/// starts.txt 记的是各片包围盒的并。逐片核对后按导出的边界确定要检查的区块。
fn compare_starts(prefix: &str) -> Vec<Start> {
    let data = exported("starts.txt");
    let mut starts = Vec::new();
    let mut lines = rows(&data);
    while let Some(header) = lines.next() {
        let fields: Vec<_> = header.strip_prefix('@').unwrap().split('|').collect();
        let n = fields[3].parse::<usize>().unwrap();
        let pieces: Vec<_> = lines.by_ref().take(n).collect();
        assert_eq!(pieces.len(), n);
        if !fields[0].starts_with(prefix) {
            continue;
        }
        let (x, z) = fields[1].split_once(',').unwrap();
        let at = (int(x), int(z));
        let starts_here = TERRAIN.structure_starts(at.0, at.1);
        let mut matching = starts_here.iter().filter(|s| &*s.structure == fields[0]);
        let s = matching.next().unwrap_or_else(|| panic!("没有起点 {header}"));
        assert!(matching.next().is_none(), "起点重复 {header}");
        assert_eq!((s.chunk.x, s.chunk.z), at);
        assert_eq!(s.pieces.len(), n, "{header}");
        let mut min = [i32::MAX; 3];
        let mut max = [i32::MIN; 3];
        for (p, line) in s.pieces.iter().zip(pieces) {
            let (lo, hi) = (p.bounding_box.min, p.bounding_box.max);
            let bounds = format!("{},{},{},{},{},{}", lo.x, lo.y, lo.z, hi.x, hi.y, hi.z);
            assert_eq!(bounds, line.split('|').nth(3).unwrap(), "{header} 的片 {line}");
            min = [min[0].min(lo.x), min[1].min(lo.y), min[2].min(lo.z)];
            max = [max[0].max(hi.x), max[1].max(hi.y), max[2].max(hi.z)];
        }
        assert_eq!(min.into_iter().chain(max).collect::<Vec<_>>(), fields[2].split(',').map(int).collect::<Vec<_>>(), "{header}");
        let chunks = (min[0] >> 4..=max[0] >> 4).flat_map(|x| (min[2] >> 4..=max[2] >> 4).map(move |z| (x, z))).collect();
        starts.push(Start { name: format!("{}@{}", fields[0], fields[1]), chunks });
    }
    starts
}

fn detailed(s: &Start) -> BTreeMap<Coord, &'static Chunk> {
    let head = format!("{}：", s.name);
    CHUNKS.iter().filter(|c| c.why.starts_with(&head)).map(|c| ((c.cx, c.cz), c)).collect()
}

/// 一格有几种原版结果时，只认导出的那几种。
fn compare_blocks(c: &Chunk, e: &Engine, tally: &mut Tally) {
    let palette: Vec<_> = c.palette.iter().map(|name| to_engine(name).unwrap_or_else(|| panic!("缺少方块 {name}"))).collect();
    for y in -64..=319 {
        for i in 0..256 {
            let (want, kind) = c.want(i, y);
            let got = e.with(i, y);
            if !want.iter().any(|&v| palette[v as usize] == got) {
                let states: Vec<_> = want.iter().map(|&v| &c.palette[v as usize]).collect();
                tally.add(kind, format!("{} 原版 {states:?}，引擎 {got}", c.at(i, y)));
            }
        }
    }
}

// vanilla-extra-structures / 启用的结构集 / 营地和原版一样
#[test]
fn camps_match_vanilla() {
    let camps = compare_starts(CAMP);
    assert!(camps.len() >= 3);
    let mut tally = Tally::default();
    for s in camps {
        let chunks = detailed(&s);
        assert_eq!(chunks.keys().copied().collect::<BTreeSet<_>>(), s.chunks, "{} 的区块", s.name);
        let loot = vanilla_loot(std::slice::from_ref(&s.name));
        assert!(!loot.is_empty() && loot.keys().all(|k| s.chunks.contains(&k.1)));
        for (at, c) in chunks {
            let e = Engine::make(&TERRAIN, at.0, at.1);
            compare_blocks(c, &e, &mut tally);
            assert_eq!(engine_loot(&e), loot.get(&(s.name.clone(), at)).cloned().unwrap_or_default(), "{} 区块 {at:?}", s.name);
        }
    }
    tally.check("废弃营地");
}

/// city.txt 的 FNV-1a 64。按 y、z、x 顺序，每格是原版状态名和一个换行。
fn section_hash(e: &Engine, at: Coord, section: i32, palette: &HashMap<BlockId, &str>) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for y in section * 16..section * 16 + 16 {
        for i in 0..256 {
            let state = e.with(i, y);
            let name = palette.get(&state).unwrap_or_else(|| panic!("区块 {at:?} 第 {i} 列 y={y} 的状态 {state} 不在原版调色板里"));
            for b in name.bytes().chain([b'\n']) {
                hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
            }
        }
    }
    hash
}

// vanilla-extra-structures / 启用的结构集 / 远古城市和原版一样
// 超过 2 秒的预算：城市占 14×14 区块，还要核对四周一圈。每个区块只生成一次，散到 8 个线程。
#[test]
fn city_matches_vanilla() {
    let [city]: [Start; 1] = compare_starts(CITY).try_into().ok().expect("导出一座城");
    let chunks = detailed(&city);
    assert_eq!(chunks.len(), 3);
    let loot = vanilla_loot(std::slice::from_ref(&city.name));
    assert_eq!(loot.values().map(Vec::len).sum::<usize>(), 14, "前提：两种箱子共 14 个");
    assert!(loot.keys().all(|k| city.chunks.contains(&k.1)));

    let data = exported("city.txt");
    let mut lines = rows(&data);
    assert_eq!(lines.next().unwrap(), format!("@{}", city.name.replace('@', "|")));
    let mut palette = HashMap::new();
    for name in lines.next().unwrap().strip_prefix("palette ").unwrap().split(' ') {
        let id = to_engine(name).unwrap_or_else(|| panic!("缺少方块 {name}"));
        assert_eq!(palette.insert(id, name), None, "引擎的 {id} 对应多个状态，其中一个是 {name}");
    }
    let mut hashes = BTreeMap::<Coord, BTreeMap<i32, Vec<u64>>>::new();
    for line in lines {
        let t: Vec<_> = line.split(' ').collect();
        let at = (int(t[0]), int(t[1]));
        let choices = t[3..].iter().map(|h| u64::from_str_radix(h, 16).unwrap()).collect();
        assert!(hashes.entry(at).or_default().insert(int(t[2]), choices).is_none());
    }
    assert_eq!(hashes.len(), 256);
    assert!(city.chunks.iter().all(|at| hashes.contains_key(at)));
    assert!(hashes.values().all(|m| m.keys().copied().eq(-4..0)));
    assert_eq!(hashes.values().flat_map(|m| m.values()).filter(|v| v.len() == 2).count(), 57, "前提：57 段和装饰先后有关");
    let coords: Vec<_> = hashes.keys().copied().collect();
    let mismatches = spread(&coords, |&at| {
        let e = Engine::make(&TERRAIN, at.0, at.1);
        if let Some(c) = chunks.get(&at) {
            let mut tally = Tally::default();
            compare_blocks(c, &e, &mut tally);
            tally.check(&c.why);
        }
        if city.chunks.contains(&at) {
            assert_eq!(engine_loot(&e), loot.get(&(city.name.clone(), at)).cloned().unwrap_or_default(), "城市区块 {at:?}");
        }
        let mut wrong = Vec::new();
        for (&section, want) in &hashes[&at] {
            let got = section_hash(&e, at, section, &palette);
            // D8 固定从起点向外生成。即使倒序的结果也来自原版，也必须命中正序。
            if want.first() != Some(&got) {
                wrong.push(format!("{at:?} 段 {section} 原版 {want:016x?}，引擎 {got:016x}"));
            }
        }
        wrong
    });
    let wrong: Vec<_> = mismatches.into_iter().flatten().collect();
    assert!(wrong.is_empty(), "和原版不同的段共 {} 个：\n{}", wrong.len(), wrong.join("\n"));
    // 上面八线程正序请求，换未使用过的缓存倒序串行请求，重点核对交叠的幽匿片。
    // 需重新生成所有受装饰次序影响的列，所以本用例超过两秒。
    let reverse = fresh();
    for &at in coords.iter().rev().filter(|at| hashes[*at].values().any(|h| h.len() == 2)) {
        let e = Engine::make(&reverse, at.0, at.1);
        for (&section, want) in &hashes[&at] {
            assert_eq!(section_hash(&e, at, section, &palette), want[0], "倒序请求 {at:?} 段 {section}");
        }
    }
    assert_eq!(TERRAIN.structure_skipped(), Vec::<(String, u64)>::new(), "有引擎缺的方块");
}

// vanilla-extra-structures / 启用的结构集 / 混合结构任务保留跨区块的幽匿
#[test]
fn city_sculk_crosses_mixed_job_boundary() {
    const RECEIVER: Coord = (11, -15);
    const SOURCE: Coord = (12, -15);
    const TREASURE: &str = "rmc_test:zz_boundary_treasure";

    let pack = modtest::RulesDir::new();
    for kind in ["structure", "structure_set"] {
        std::fs::create_dir_all(pack.path().join("data/rmc_test/worldgen").join(kind)).expect("建边界测试的数据包目录");
    }
    // 宝藏只碰到起点区块，且不调整地形。它所在的生成步骤早于城市，不改变城市在本步骤内的编号。
    pack.write(
        "data/rmc_test/worldgen/structure/zz_boundary_treasure.json",
        r##"{
            "type": "minecraft:buried_treasure",
            "biomes": "#minecraft:is_overworld",
            "step": "underground_structures",
            "spawn_overrides": {"misc": {"bounding_box": "piece", "spawns": []}}
        }"##,
    );
    // 种子 12345 在 64×64 的散布格 (0,-1) 里依次抽到偏移 11、49。
    pack.write(
        "data/rmc_test/worldgen/structure_set/zz_boundary_treasure.json",
        r#"{
            "structures": [{"structure": "rmc_test:zz_boundary_treasure", "weight": 1}],
            "placement": {"type": "minecraft:random_spread", "spacing": 64, "separation": 0, "salt": 23717, "spread_type": "linear", "frequency": 1.0}
        }"#,
    );

    setup();
    let expected = to_engine("minecraft:sculk").expect("前提：登记了幽匿方块");
    let registry = installed();
    let preset = registry.preset("minecraft:normal").expect("前提：登记了普通世界预设");
    let mut stem = preset.overworld.clone();
    stem.settings["features"] = serde_json::json!(false);
    let settings = stem.settings.clone();
    let generated = Generated::default();
    let packs = [world::PackAt::Path(pack.path().to_owned())];
    let ctx = GeneratorContext {
        seed: 12345,
        settings: &settings,
        dimension: &preset.overworld.dimension,
        jar: Some(&JAR),
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &registry.biome_tags,
        packs: &packs,
    };
    let generate = |order: [Coord; 2]| {
        let terrain = registry.create(preset.id, stem.clone(), &ctx).expect("建带边界测试数据包的世界");
        assert!(terrain.structure_sets().iter().any(|id| id == TREASURE), "前提：启用了自定义宝藏结构集");
        let chunks: BTreeMap<_, _> = order.into_iter().map(|at| (at, Engine::make(&terrain, at.0, at.1))).collect();

        // 生成后再查结构引用，让两种请求次序都从未使用过的缓存开始。
        let city = terrain.structure_starts(11, -11).into_iter().find(|s| &*s.structure == CITY).expect("前提：有导出的远古城市");
        let treasure = terrain.structure_starts(RECEIVER.0, RECEIVER.1).into_iter().find(|s| &*s.structure == TREASURE).expect("前提：接收区块有自定义宝藏起点");
        assert!(treasure.coded.is_some(), "前提：宝藏有代码放置任务");
        let receiver = terrain.spawn_boxes(RECEIVER.0, RECEIVER.1);
        assert_eq!(receiver.len(), 2, "前提：接收区块有两种结构引用");
        assert_eq!(receiver[0].bounds, [[185, 90, -231]; 2], "前提：宝藏任务先放，包围盒局限在接收区块");
        let (lo, hi) = (city.bounding_box.min, city.bounding_box.max);
        let city_bounds = [[lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z]];
        assert_eq!(receiver[1].bounds, city_bounds, "前提：接收区块也有城市任务");
        let source = terrain.spawn_boxes(SOURCE.0, SOURCE.1);
        assert_eq!(source.iter().map(|b| b.bounds).collect::<Vec<_>>(), [city_bounds], "前提：来源区块只有城市的结构引用");
        let patches_at = |at| {
            city.pieces
                .iter()
                .filter(|p| {
                    let pos = p.bounding_box.min;
                    (pos.x >> 4, pos.z >> 4) == at && p.element.text() == "feature:minecraft:sculk_patch_ancient_city"
                })
                .count()
        };
        assert_eq!(patches_at(SOURCE), 2, "前提：来源区块有两个幽匿地物片");
        assert_eq!(patches_at(RECEIVER), 0, "前提：接收区块的幽匿来自邻居");

        // 26.3 整城正序导出：在 (184,-52,-240) 是石头，倒序才是幽匿。正序跨界的幽匿在 (191,-52,-238)。
        assert_eq!(chunks[&RECEIVER].with(8, -52), to_engine("minecraft:stone").unwrap(), "请求次序 {order:?} 错用了倒序结果");
        assert_eq!(chunks[&RECEIVER].with(2 * 16 + 15, -52), expected, "请求次序 {order:?} 丢掉了跨界的幽匿");
        // 自定义宝藏远在城市上方。两个区块的地下八段都必须与原版正序相同，不能只比请求顺序。
        let data = exported("city.txt");
        let mut lines = rows(&data).skip(1);
        let palette = lines.next().unwrap().strip_prefix("palette ").unwrap().split(' ').map(|s| (to_engine(s).unwrap(), s)).collect();
        let mut checked = BTreeSet::new();
        for line in lines {
            let t: Vec<_> = line.split(' ').collect();
            let at = (int(t[0]), int(t[1]));
            if let Some(chunk) = chunks.get(&at) {
                let section = int(t[2]);
                let want = u64::from_str_radix(t[3], 16).unwrap();
                assert_eq!(section_hash(chunk, at, section, &palette), want, "请求次序 {order:?}，区块 {at:?} 段 {section}");
                assert!(checked.insert((at, section)));
            }
        }
        assert_eq!(checked.len(), 8);
        chunks
    };
    let forward = generate([RECEIVER, SOURCE]);
    let reverse = generate([SOURCE, RECEIVER]);
    for at in [RECEIVER, SOURCE] {
        for y in -64..0 {
            for i in 0..256 {
                assert_eq!(forward[&at].with(i, y), reverse[&at].with(i, y), "区块 {at:?} 第 {i} 列 y={y} 随请求次序改变");
            }
        }
    }
}

// vanilla-extra-structures / 启用的结构集 / 远古城市里不刷怪
#[test]
fn no_spawns_in_city() {
    let starts = TERRAIN.structure_starts(11, -11);
    let city = starts.iter().find(|s| &*s.structure == CITY).expect("前提：有远古城市");
    let (a, b) = (city.bounding_box.min, city.bounding_box.max);
    let bounds = [[a.x, a.y, a.z], [b.x, b.y, b.z]];
    for p in [bounds[0], [176, -45, -176], bounds[1]] {
        let boxes = TERRAIN.spawn_boxes(p[0] >> 4, p[2] >> 4);
        let city_box = boxes.iter().find(|s| s.bounds == bounds).expect("城市的区块有结构生成名单");
        assert_eq!(city_box.overrides.len(), 8);
        for cat in ["monster", "creature", "ambient", "axolotls", "underground_water_creature", "water_creature", "water_ambient", "misc"] {
            assert_eq!(city_box.at(p, cat), Some(&[][..]), "{p:?} 的 {cat}");
            for y in [a.y - 1, b.y + 1] {
                assert_eq!(city_box.at([p[0], y, p[2]], cat), None, "同一列盒子外面按群系选 {cat}");
            }
        }
    }
}

// vanilla-extra-structures / 启用的结构集 / 藏宝图
#[test]
fn shipwreck_map_points_at_treasure() {
    setup();
    let mut g = CommandGame::with_mods(&[&vanilla_extra::MOD], Some(&JAR));
    g.host.terrain = Some(build(&installed()));
    let result = g.run("locate structure minecraft:buried_treasure");
    assert!(result.error.is_none() && result.results.iter().any(|r| r.0), "找不到宝藏：{result:?}");
    let said = text(result.feedback.first().unwrap());
    let pos = said.split_once('[').unwrap().1.split_once(']').unwrap().0;
    let coords: Vec<_> = pos.split(", ").collect();
    let at = (int(coords[0]), int(coords[2]));
    assert_eq!(at, (761, 409), "原版 locate.txt 从原点找到的宝藏");
    let loot = roll(&mut g, "minecraft:chests/shipwreck_map");
    let maps: Vec<_> = loot.iter().filter(|s| s.name() == "buried_treasure_map").collect();
    assert_eq!(maps.len(), 1, "应有一张藏宝图：{loot:?}");
    assert_ne!(maps[0].tag, 0);
    assert!(g.host.game.lv.map(maps[0].tag).is_some());
    assert_mark(maps[0], "red_x", at);
}
