//! 官方 jar 和 Katter's Structures 的拼图式结构、选址、真实结构的密度，和原版 26.3 导出的对照
//! （openspec 变更 structure-jigsaw，design.md D9、D10）。
//!
//! 要本机的两个 jar：官方 26.3 客户端 jar（`assets::find_jar`）和 `Katters Structures v2.9.jar`（找的地方见
//! `common::katters_jar`）。都不进仓库，找不到直接失败，所以这个文件在 `tools/ci/test.ps1` 的本机清单里。
//! 对照数据是 `tests/data/jar_pieces.txt` 和 `jar_structures.txt`，由 `tools/结构导出/` 导出；导出时的群系条件恒真。

use crate::common;

use common::*;
use rayon::prelude::*;
use std::sync::LazyLock;
use structure::{Beardifier, ChunkGeneratorStructureState, ChunkPos, StructureData, StructureStart, Terrain};

/// 几个测试共用一份。
static DATA: LazyLock<StructureData> = LazyLock::new(jar_data);

/// 有不一致就失败，写出总数和前 10 条。
fn report(what: &str, total: usize, bad: &[String]) {
    let first = bad.iter().take(10).map(String::as_str).collect::<Vec<_>>().join("\n");
    assert!(bad.is_empty(), "{what}：核对 {total} 个，{} 处不一致，前 10 处：\n{first}", bad.len());
}

fn case_name(c: &StructureCase) -> String {
    format!("{}|{:?}|种子 {}|区块 {},{}", c.id, c.terrain, c.seed, c.chunk.x, c.chunk.z)
}

fn generate(id: &str, terrain: TestTerrain, seed: i64, chunk: ChunkPos) -> Option<StructureStart> {
    let structure = DATA.structure(id).unwrap_or_else(|| panic!("没有登记结构 {id}"));
    structure.generate(&DATA, &terrain, seed, chunk, &|_| true)
}

/// 一个结构的 `片数|包围盒或-|片清单哈希`。
fn summary(start: Option<&StructureStart>) -> String {
    let mut h = LineHash::default();
    for p in start.iter().flat_map(|s| &s.pieces) {
        h.line(&piece_line(p));
    }
    let bounds = start.map_or("-".to_string(), |s| box_text(&s.bounding_box));
    format!("{}|{bounds}|{}", h.lines, h.text())
}

fn expected_summary(c: &StructureCase) -> String {
    format!("{}|{}|{}", c.count, c.bounding_box, c.hash)
}

/// 逐行比，多出来的和缺的也算不一致。
fn compare_lines(name: &str, expected: &[&str], actual: &[String]) -> Vec<String> {
    (0..expected.len().max(actual.len()))
        .filter_map(|i| {
            let e = expected.get(i).copied().unwrap_or("（没有）");
            let a = actual.get(i).map_or("（没有）", String::as_str);
            (e != a).then(|| format!("{name} 第 {i} 个\n  期望 {e}\n  实际 {a}"))
        })
        .collect()
}

/// `jar_pieces.txt` 的全部用例：18 个废弃营地和平原村庄，两种地形，各 4 个种子加区块。
fn verbose_cases(text: &str) -> Vec<StructureCase<'_>> {
    let cases = structure_cases(&section(text, ""));
    assert_eq!(cases.len(), 19 * 2 * 4, "对照数据不全");
    for c in &cases {
        assert_eq!(c.pieces.len(), c.count, "对照数据的明细行数：{}", case_name(c));
    }
    cases
}

// 能力 structure-jigsaw / 需求 读结构数据 / 场景 官方 jar 和 Katter's 全部读得出来
#[test]
fn jars_load_without_warnings() {
    report("加载时的警告", 0, &DATA.warnings());

    let text = dump("jar_structures.txt");
    let counts = section(&text, "")[0];
    let actual = format!(
        "counts|{}|{}|{}|{}",
        DATA.pool_ids().len(),
        DATA.processor_list_ids().len(),
        DATA.structure_ids().len(),
        DATA.structure_set_ids().len()
    );
    assert_eq!(actual, counts, "模板池|处理器列表|拼图式结构|结构集");

    let ids = DATA.structure_ids();
    let in_namespace = |ns: &str| ids.iter().filter(|id| id.starts_with(ns)).count();
    assert_eq!((in_namespace("minecraft:"), in_namespace("kattersstructures:")), (28, 41));
    let mut expected_ids: Vec<&str> = structure_cases(&section(&text, "structures")).iter().map(|c| c.id).collect();
    expected_ids.dedup();
    // 导出程序把注册表按 id 的字符串排了序（Dump.java 的 sorted()）；structure_ids() 是原版注册表的次序（先路径后命名空间），排成一样的再比
    let mut sorted_ids = ids.clone();
    sorted_ids.sort();
    assert_eq!(sorted_ids, expected_ids, "拼图式结构的清单");
    let mut registry_ids = ids.clone();
    registry_ids.sort_by(|a, b| ::structure::registry::registry_order(a, b));
    assert_eq!(ids, registry_ids, "清单要照注册表的次序");
    assert!(ids.iter().position(|id| *id == "kattersstructures:armory") > ids.iter().position(|id| *id == "minecraft:ancient_city"), "ancient_city 的路径在 armory 前面");
}

// 能力 structure-jigsaw / 需求 拼接 / 场景 废弃营地和村庄逐片一致
#[test]
fn camps_and_village_match_piece_by_piece() {
    let text = dump("jar_pieces.txt");
    let cases = verbose_cases(&text);
    let bad: Vec<String> = cases
        .par_iter()
        .flat_map_iter(|c| {
            let name = case_name(c);
            let start = generate(c.id, c.terrain, c.seed, c.chunk);
            // 明细行最后两栏是方块的行数和哈希，这里只比前面的
            let expected: Vec<&str> = c.pieces.iter().map(|l| l.rsplitn(3, '|').nth(2).unwrap()).collect();
            let actual: Vec<String> = start.iter().flat_map(|s| &s.pieces).map(piece_line).collect();
            let mut bad = compare_lines(&name, &expected, &actual);
            let (e, a) = (expected_summary(c), summary(start.as_ref()));
            if e != a {
                bad.push(format!("{name} 片数|包围盒|哈希\n  期望 {e}\n  实际 {a}"));
            }
            bad
        })
        .collect();
    report("废弃营地和村庄的片", cases.iter().map(|c| c.count).sum(), &bad);
}

// 能力 structure-jigsaw / 需求 片的方块 / 场景 和原版放下的一致
#[test]
fn camps_and_village_blocks_match() {
    let text = dump("jar_pieces.txt");
    let cases = verbose_cases(&text);
    let bad: Vec<String> = cases
        .par_iter()
        .flat_map_iter(|c| {
            let world = TestWorld::new(DATA.blocks(), c.seed);
            let start = generate(c.id, c.terrain, c.seed, c.chunk);
            let actual: Vec<String> = start
                .iter()
                .flat_map(|s| s.pieces.iter().map(move |p| (p, s.reference_pos())))
                .map(|(p, reference)| format!("{}|{}", piece_line(p), piece_blocks_hash(&DATA, &world, p, reference, full_nbt(c.id))))
                .collect();
            compare_lines(&case_name(c), &c.pieces, &actual)
        })
        .collect();
    report("废弃营地和村庄每片的方块", cases.iter().map(|c| c.count).sum(), &bad);
}

// 能力 structure-jigsaw / 需求 拼接 / 场景 全部拼图式结构
#[test]
fn every_jigsaw_structure_matches() {
    let text = dump("jar_structures.txt");
    let cases = structure_cases(&section(&text, "structures"));
    assert_eq!(cases.len(), 69 * 2 * 8, "对照数据不全");
    let bad: Vec<String> = cases
        .par_iter()
        .filter_map(|c| {
            let (e, a) = (expected_summary(c), summary(generate(c.id, c.terrain, c.seed, c.chunk).as_ref()));
            (e != a).then(|| format!("{}\n  期望 {e}\n  实际 {a}", case_name(c)))
        })
        .collect();
    report("拼图式结构", cases.len(), &bad);
}

/// `placement` 段里某一种行，按 `|` 切开。
fn placement_rows<'a>(text: &'a str, kind: &str) -> Vec<Vec<&'a str>> {
    section(text, "placement").into_iter().map(|l| l.split('|').collect::<Vec<_>>()).filter(|f| f[0] == kind).collect()
}

// 能力 structure-jigsaw / 需求 选址 / 场景 随机散布
#[test]
fn random_spread_matches() {
    let text = dump("jar_structures.txt");
    let rows = placement_rows(&text, "spread");
    // 官方 20 个结构集，加 Katter's 的 2 个，各 3 个种子
    assert_eq!(rows.iter().filter(|f| f[1].starts_with("minecraft:")).count(), 20 * 3, "对照数据不全");
    assert_eq!(rows.len(), 22 * 3, "对照数据不全");
    let bad: Vec<String> = rows
        .par_iter()
        .filter_map(|f| {
            let (set, seed) = (f[1], f[2].parse().unwrap());
            let state = ChunkGeneratorStructureState::new(&DATA, &TestTerrain::Flat, seed);
            let mut h = LineHash::default();
            for x in -100..100 {
                for z in -100..100 {
                    if state.is_structure_chunk(set, ChunkPos::new(x, z)) {
                        h.line(&format!("{x} {z}"));
                    }
                }
            }
            let (e, a) = (format!("{}|{}", f[3], f[4]), h.counted());
            (e != a).then(|| format!("{set} 种子 {seed}：期望 {e}，实际 {a}"))
        })
        .collect();
    report("随机散布的起点", rows.len(), &bad);
}

// 能力 structure-jigsaw / 需求 选址 / 场景 同心环
#[test]
fn concentric_rings_match() {
    let text = dump("jar_structures.txt");
    let rows = placement_rows(&text, "rings");
    assert_eq!(rows.len(), 3 * 2, "对照数据不全");
    let bad: Vec<String> = rows
        .par_iter()
        .flat_map_iter(|f| {
            let (set, biomes, seed) = (f[1], f[2], f[3].parse().unwrap());
            let terrain: &dyn Terrain = match biomes {
                "plains" => &TestTerrain::Flat,
                "checker" => &Checker,
                _ => panic!("没有群系布局 {biomes}"),
            };
            let expected: Vec<&str> = f[4].split(' ').collect();
            assert_eq!(expected.len(), 128, "对照数据不全：{set} {biomes} {seed}");
            let state = ChunkGeneratorStructureState::new(&DATA, terrain, seed);
            let actual: Vec<String> = state.ring_positions(set).unwrap_or_default().iter().map(|c| format!("{},{}", c.x, c.z)).collect();
            compare_lines(&format!("{set}|{biomes}|种子 {seed}"), &expected, &actual)
        })
        .collect();
    report("同心环的位置", rows.len() * 128, &bad);
}

// 能力 structure-jigsaw / 需求 改地形的密度 / 场景 真实结构
#[test]
fn beardifier_matches_for_real_structures() {
    let text = dump("jar_structures.txt");
    let rows = placement_rows(&text, "beard");
    for id in ["minecraft:village_plains", "minecraft:trial_chambers"] {
        assert_eq!(rows.iter().filter(|f| f[1] == id).count(), 9, "对照数据不全：{id}");
    }
    assert_eq!(rows.len(), 18, "对照数据不全");
    let bad: Vec<String> = rows
        .par_iter()
        .filter_map(|f| {
            let (id, seed, chunk, sampled) = (f[1], f[2].parse().unwrap(), parse_chunk(f[3]), parse_chunk(f[4]));
            let name = format!("{id} 区块 {}", f[4]);
            let Some(start) = generate(id, TestTerrain::Hills, seed, chunk) else {
                return Some(format!("{name}：没有生成出结构"));
            };
            let beardifier = Beardifier::for_structures_in_chunk(&[&start], sampled);
            let mut h = LineHash::default();
            let mut nonzero = 0;
            // 采样的点和次序照 Dump.java 的 beardReal()；包围盒是外扩过的那个
            for x in (0..16).step_by(3) {
                for z in (0..16).step_by(3) {
                    for y in (start.bounding_box.min.y - 30..=start.bounding_box.max.y + 30).step_by(2) {
                        // 加 0 把负零变成正零
                        let v = beardifier.sample(sampled.x * 16 + x, y, sampled.z * 16 + z) + 0.0;
                        if v != 0.0 {
                            nonzero += 1;
                        }
                        h.line(&format!("{:08x}", v.to_bits()));
                    }
                }
            }
            let (e, a) = (format!("{}|{}", f[5], f[6]), format!("{nonzero}|{}", h.text()));
            (e != a).then(|| format!("{name}：期望 {e}，实际 {a}"))
        })
        .collect();
    report("真实结构的密度", rows.len(), &bad);
}
