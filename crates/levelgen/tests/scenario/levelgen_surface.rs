//! 规格 levelgen-surface 的场景测试。对照数据见 tests/data/README.md，全部要求完全相等。

use levelgen::*;
use std::collections::HashMap;
use std::io::Read;
use std::ops::Range;
use std::sync::OnceLock;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/");
const MIN_Y: i32 = -64;
const HEIGHT: usize = 384;
/// 两种取法，名字和对照数据的文件名一致。
const FULL: usize = 0;
const SOLID: usize = 1;
const TAKES: [&str; 2] = ["full", "solid"];

type Pos = (i64, i32, i32);
/// 一个区块的方块，下标 (z * 16 + x) * 384 + (y + 64)。
type Blocks = Vec<BlockState>;

fn zipped(name: &str) -> &'static str {
    static FILES: OnceLock<HashMap<String, String>> = OnceLock::new();
    let files = FILES.get_or_init(|| {
        let file = std::fs::File::open(format!("{DATA}chunks.zip")).expect("打不开 chunks.zip");
        let mut zip = zip::ZipArchive::new(file).expect("chunks.zip 不是有效的 zip");
        (0..zip.len())
            .map(|i| {
                let mut entry = zip.by_index(i).unwrap();
                let mut s = String::new();
                entry.read_to_string(&mut s).unwrap();
                (entry.name().to_string(), s)
            })
            .collect()
    });
    files.get(name).unwrap_or_else(|| panic!("chunks.zip 里没有 {name}"))
}

/// chunks.txt 的每一行：种子、cx、cz。
fn chunks() -> &'static [Pos] {
    static C: OnceLock<Vec<Pos>> = OnceLock::new();
    C.get_or_init(|| {
        let list: Vec<Pos> = std::fs::read_to_string(format!("{DATA}chunks.txt"))
            .expect("读不了 chunks.txt")
            .lines()
            .map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                (f[0].parse().unwrap(), f[1].parse().unwrap(), f[2].parse().unwrap())
            })
            .collect();
        assert!(!list.is_empty(), "chunks.txt 是空的");
        list
    })
}

/// 对照数据里一个区块的方块；`file` 如 "full_surface"。
fn expected((seed, cx, cz): Pos, file: &str) -> Blocks {
    let name = format!("{seed}/{cx}_{cz}/{file}.txt");
    let mut lines = zipped(&name).lines();
    let palette: Vec<BlockState> = lines.next().unwrap().split_whitespace().map(BlockState::of).collect();
    let mut blocks = Vec::with_capacity(256 * HEIGHT);
    for (i, line) in lines.enumerate() {
        for run in line.split_whitespace() {
            let (id, count) = run.split_once('*').unwrap();
            blocks.extend(std::iter::repeat_n(palette[id.parse::<usize>().unwrap()], count.parse().unwrap()));
        }
        assert_eq!(blocks.len(), (i + 1) * HEIGHT, "{name} 第 {i} 列不是 384 格");
    }
    assert_eq!(blocks.len(), 256 * HEIGHT, "{name} 不是 256 列");
    blocks
}

fn data() -> &'static WorldgenData {
    static D: OnceLock<WorldgenData> = OnceLock::new();
    D.get_or_init(|| {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它");
        WorldgenData::open(&jar).unwrap()
    })
}

/// 用一种取法生成 chunks.txt 的全部区块（次序相同），几条测试共用。
/// 两种取法可能同时在算，各用 2 个线程，合起来不超过 4 个。
fn generated(take: usize) -> &'static [Blocks] {
    static G: [OnceLock<Vec<Blocks>>; 2] = [const { OnceLock::new() }; 2];
    G[take].get_or_init(|| {
        let mut generators: HashMap<i64, ChunkGenerator> = HashMap::new();
        for &(seed, ..) in chunks() {
            generators.entry(seed).or_insert_with(|| {
                let full = data().noise_settings("overworld").unwrap();
                let settings = if take == SOLID { full.without_caves().unwrap() } else { full };
                ChunkGenerator::new(data(), settings, MultiNoiseBiomeSource::overworld(), seed).unwrap()
            });
        }
        let generators = &generators;
        let one = move |&(seed, cx, cz): &Pos| {
            let chunk = generators[&seed].generate(cx, cz);
            assert_eq!((chunk.min_y(), chunk.height()), (MIN_Y, HEIGHT as i32), "区块的高度范围");
            let columns = (0..16).flat_map(|z| (0..16).map(move |x| (x, z)));
            columns.flat_map(|(x, z)| (MIN_Y..MIN_Y + HEIGHT as i32).map(move |y| (x, y, z))).map(|(x, y, z)| chunk.get(x, y, z)).collect::<Blocks>()
        };
        std::thread::scope(|s| {
            let threads: Vec<_> =
                chunks().chunks(chunks().len().div_ceil(2)).map(|part| s.spawn(move || part.iter().map(one).collect::<Vec<_>>())).collect();
            threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
        })
    })
}

/// 逐格比铺完地表的区块，只比选中的区块和高度；失败时列前几处和总数。
fn compare(take: usize, wanted: impl Fn(Pos) -> bool, heights: &[Range<i32>]) {
    let (mut total, mut wrong, mut wrong_chunks, mut first) = (0, 0, 0, Vec::new());
    for (&pos, actual) in chunks().iter().zip(generated(take)).filter(|(p, _)| wanted(**p)) {
        let expected = expected(pos, &format!("{}_surface", TAKES[take]));
        let before = wrong;
        for column in 0..256 {
            for y in heights.iter().cloned().flatten() {
                let i = column * HEIGHT + (y - MIN_Y) as usize;
                total += 1;
                if expected[i] == actual[i] {
                    continue;
                }
                wrong += 1;
                // 每个区块最多列 3 处，免得全是同一个区块的
                if first.len() < 12 && wrong - before <= 3 {
                    let (seed, cx, cz) = pos;
                    let (x, z) = (cx * 16 + column as i32 % 16, cz * 16 + column as i32 / 16);
                    first.push(format!("种子 {seed} 区块 ({cx}, {cz}) 方块 ({x}, {y}, {z})：期望 {}，实际 {}", expected[i].name(), actual[i].name()));
                }
            }
        }
        wrong_chunks += (wrong > before) as usize;
    }
    assert!(total > 0, "一格都没比");
    assert!(wrong == 0, "{} 取法铺地表后：{total} 格里 {wrong} 格不一致，分布在 {wrong_chunks} 个区块，前几处：\n{}", TAKES[take], first.join("\n"));
}

const ALL_HEIGHTS: [Range<i32>; 1] = [MIN_Y..MIN_Y + HEIGHT as i32];

// 场景：完整取法铺地表后
#[test]
fn full_surface() {
    compare(FULL, |_| true, &ALL_HEIGHTS);
}

// 场景：底层取法铺地表后
#[test]
fn solid_surface() {
    compare(SOLID, |_| true, &ALL_HEIGHTS);
}

/// 区块的群系调色板里有没有这个群系。
fn has_biome((seed, cx, cz): Pos, biome: &str) -> bool {
    zipped(&format!("{seed}/{cx}_{cz}/biomes.txt")).lines().next().unwrap().split_whitespace().any(|b| b == biome)
}

// 场景：特殊群系的地表
#[test]
fn special_biome_surface() {
    // 群系（几个里有一个就行）、它的区块里必须出现的特征方块（几个里有一个就行）
    let special: [(&str, &[&str], &[&str]); 6] = [
        ("恶地", &["minecraft:badlands"], &["minecraft:orange_terracotta"]),
        ("风蚀恶地", &["minecraft:eroded_badlands"], &["minecraft:orange_terracotta"]),
        ("冰冻海洋", &["minecraft:frozen_ocean"], &["minecraft:packed_ice"]),
        ("沙漠", &["minecraft:desert"], &["minecraft:sandstone", "minecraft:sand"]),
        ("沼泽", &["minecraft:swamp", "minecraft:mangrove_swamp"], &["minecraft:mud", "minecraft:grass_block"]),
        ("雪坡", &["minecraft:snowy_slopes"], &["minecraft:snow_block", "minecraft:powder_snow"]),
    ];
    let in_biomes = |pos: Pos, biomes: &[&str]| biomes.iter().any(|b| has_biome(pos, b));
    for (what, biomes, features) in special {
        let found: Vec<Pos> = chunks().iter().copied().filter(|p| in_biomes(*p, biomes)).collect();
        assert!(!found.is_empty(), "对照数据里没有{what}的区块");
        for take in TAKES {
            let shown = found.iter().any(|p| expected(*p, &format!("{take}_surface")).iter().any(|b| features.contains(&b.name())));
            assert!(shown, "对照数据（{take}）里{what}的区块没有特征方块 {features:?}");
        }
    }
    // 石柱：风蚀恶地里铺地表前是空气、铺完是方块的格子
    let pillar = chunks().iter().filter(|p| has_biome(**p, "minecraft:eroded_badlands")).any(|p| {
        let (before, after) = (expected(*p, "full_fill"), expected(*p, "full_surface"));
        before.iter().zip(&after).any(|(b, a)| b.is_air() && !a.is_air())
    });
    assert!(pillar, "对照数据里风蚀恶地的区块没有石柱，要换一个有石柱的区块");
    // 水面：沼泽里原本是石头、铺完是水的格子
    let pond = chunks().iter().filter(|p| has_biome(**p, "minecraft:swamp")).any(|p| {
        let (before, after) = (expected(*p, "full_fill"), expected(*p, "full_surface"));
        before.iter().zip(&after).any(|(b, a)| !b.is_air() && !b.is_fluid() && a.is_fluid())
    });
    assert!(pond, "对照数据里沼泽的区块没有铺出来的水，要换一个有水的区块");
    for take in [FULL, SOLID] {
        compare(take, |p| special.iter().any(|(_, biomes, _)| in_biomes(p, biomes)), &ALL_HEIGHTS);
    }
}

// 场景：不认识的规则（规则）
#[test]
fn unknown_rule_type() {
    unknown_type(
        "material_rule/inner.json",
        "testmod:odd_rule",
        |kind| {
            vec![
                ("material_rule/top.json", r#"{"type":"minecraft:sequence","sequence":["minecraft:inner"]}"#.into()),
                (
                    "material_rule/inner.json",
                    format!(
                        r#"{{"type":"minecraft:condition","if_true":{{"type":"minecraft:steep"}},"then_run":{{"type":"{kind}","result_state":"minecraft:stone"}}}}"#
                    ),
                ),
            ]
        },
        "minecraft:block",
    );
}

// 场景：不认识的规则（条件）
#[test]
fn unknown_condition_type() {
    unknown_type(
        "material_condition/inner.json",
        "testmod:odd_condition",
        |kind| {
            vec![
                (
                    "material_rule/top.json",
                    r#"{"type":"minecraft:condition","if_true":"minecraft:inner","then_run":{"type":"minecraft:block","result_state":"minecraft:stone"}}"#
                        .into(),
                ),
                ("material_condition/inner.json", format!(r#"{{"type":"minecraft:not","invert":{{"type":"{kind}"}}}}"#)),
            ]
        },
        "minecraft:steep",
    );
}

/// 从 material_rule/top 走引用到 `file` 里嵌套着的那个类型：换成认识的 `known` 能读，换成 `unknown` 要报出文件和类型。
fn unknown_type(file: &str, unknown: &str, files: impl Fn(&str) -> Vec<(&'static str, String)>, known: &str) {
    // 在建数据时还是取规则时报错都行
    let read = |kind: &str| {
        let files = files(kind);
        WorldgenData::from_files(files.iter().map(|(path, json)| (*path, json.as_str()))).and_then(|d| d.material_rule("minecraft:top").map(|_| ()))
    };
    if let Err(e) = read(known) {
        panic!("类型都认识时应该能读：{e}");
    }
    let error = read(unknown).expect_err("有不认识的类型，应该返回错误").to_string();
    assert!(error.contains(file), "错误里没有出错的文件 {file}：{error}");
    assert!(error.contains(unknown), "错误里没有不认识的类型 {unknown}：{error}");
}

// 场景：世界底部
#[test]
fn world_bottom() {
    // 最底下五层（多比一层，确认基岩到此为止）和深板岩过渡的八层
    let heights = [-64..-58, 0..8];
    let names = |range: Range<i32>| -> Vec<&'static str> {
        let blocks = expected(chunks()[0], "full_surface");
        (0..256).flat_map(|c| range.clone().map(move |y| c * HEIGHT + (y - MIN_Y) as usize)).map(|i| blocks[i].name()).collect()
    };
    let (bottom, middle) = (names(-63..-59), names(1..8));
    assert!(bottom.contains(&"minecraft:bedrock") && bottom.contains(&"minecraft:deepslate"), "对照数据里没有基岩的过渡");
    assert!(middle.contains(&"minecraft:stone") && middle.contains(&"minecraft:deepslate"), "对照数据里没有深板岩的过渡");
    for take in [FULL, SOLID] {
        compare(take, |_| true, &heights);
    }
}
