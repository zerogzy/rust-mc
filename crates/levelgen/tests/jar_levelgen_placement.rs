//! 规格 levelgen-placement 里要读官方 jar 的场景测试。对照数据见 tests/data/features/README.md，全部要求完全相等。

use levelgen::feature::*;
use levelgen::*;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/features/");
const MIN_Y: i32 = -64;
const SEA_LEVEL: i32 = 63;
const THREADS: usize = 4;

fn jar() -> PathBuf {
    assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它")
}

fn features() -> &'static Arc<FeatureData> {
    static D: OnceLock<Arc<FeatureData>> = OnceLock::new();
    D.get_or_init(|| Arc::new(FeatureData::open(&jar()).unwrap()))
}

fn read(file: &str) -> String {
    std::fs::read_to_string(format!("{DATA}{file}")).unwrap_or_else(|e| panic!("读不了 {file}：{e}"))
}

/// 主世界的群系，按第一次出现的次序。
fn overworld_biomes() -> Vec<BiomeKey> {
    let mut biomes = Vec::new();
    for (_, biome) in MultiNoiseBiomeSource::overworld().parameters() {
        if !biomes.contains(biome) {
            biomes.push(*biome);
        }
    }
    assert!(!biomes.is_empty(), "主世界一个群系都没有");
    biomes
}

/// order.txt 的每一行：阶段、名字（带命名空间）、是不是不做的。
fn expected_order() -> Vec<(usize, String, bool)> {
    let order: Vec<_> = read("order.txt")
        .lines()
        .map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            assert!(f.len() == 2 || (f.len() == 3 && f[2] == "skip"), "order.txt 里看不懂的一行：{line}");
            (f[0].parse().unwrap(), format!("minecraft:{}", f[1]), f.len() == 3)
        })
        .collect();
    assert!(!order.is_empty(), "order.txt 是空的");
    order
}

// 场景：主世界的总次序
#[test]
fn overworld_order() {
    let decorator = Decorator::new(features().clone(), &overworld_biomes()).unwrap();
    let line = |(step, name, skip): &(usize, String, bool)| format!("{step} {name}{}", if *skip { " skip" } else { "" });
    let expected: Vec<String> = expected_order().iter().map(line).collect();
    let actual: Vec<String> = (decorator.order().iter().enumerate())
        .flat_map(|(step, names)| names.iter().map(move |name| (step, name.clone(), is_underground(name))))
        .map(|entry| line(&entry))
        .collect();
    let none = "（没有）".to_string();
    let wrong: Vec<String> = (0..expected.len().max(actual.len()))
        .map(|i| (i + 1, expected.get(i).unwrap_or(&none), actual.get(i).unwrap_or(&none)))
        .filter(|(_, e, a)| e != a)
        .map(|(n, e, a)| format!("第 {n} 行：期望 {e}，实际 {a}"))
        .collect();
    assert!(wrong.is_empty(), "期望 {} 行、实际 {} 行，{} 行不一致：\n{}", expected.len(), actual.len(), wrong.len(), wrong.join("\n"));
}

/// positions.txt 的一行。
struct Place {
    name: String,
    seed: i64,
    positions: Vec<[i32; 3]>,
    next: i64,
}

/// positions.txt 的一段：区块和它的各行。
fn sections() -> Vec<([i32; 2], Vec<Place>)> {
    let mut sections: Vec<([i32; 2], Vec<Place>)> = Vec::new();
    for line in read("positions.txt").lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        match f[0] {
            "chunk" => {
                assert_eq!((f.len(), f[1]), (4, "0"), "世界种子只有 0：{line}");
                sections.push(([f[2].parse().unwrap(), f[3].parse().unwrap()], Vec::new()));
            }
            "place" => {
                let (next, positions) = f[3..].split_last().unwrap();
                let position = |p: &&str| {
                    let v: Vec<i32> = p.split(',').map(|n| n.parse().unwrap()).collect();
                    <[i32; 3]>::try_from(v).unwrap()
                };
                sections.last_mut().expect("place 前面要有 chunk").1.push(Place {
                    name: format!("minecraft:{}", f[1]),
                    seed: f[2].parse().unwrap(),
                    positions: positions.iter().map(position).collect(),
                    next: next.strip_prefix("next:").expect("行末要有 next:").parse().unwrap(),
                });
            }
            _ => panic!("positions.txt 里看不懂的一行：{line}"),
        }
    }
    sections
}

/// 位置太多时只写前几个和总数。
fn show(positions: &[[i32; 3]], next: i64) -> String {
    let shown: Vec<String> = positions.iter().take(8).map(|[x, y, z]| format!("{x},{y},{z}")).collect();
    let more = if positions.len() > 8 { " …" } else { "" };
    format!("{} 个 [{}{more}] next:{next}", positions.len(), shown.join(" "))
}

// 场景：每个放置配置给出的位置
#[test]
fn positions() {
    let sections = sections();
    // 主世界地表的每个放置配置都要比到
    let covered: BTreeSet<&str> = sections.iter().flat_map(|(_, places)| places).map(|p| p.name.as_str()).collect();
    let order = expected_order();
    let missing: Vec<&str> = order.iter().filter(|(_, name, skip)| !skip && !covered.contains(name.as_str())).map(|(_, name, _)| name.as_str()).collect();
    assert!(missing.is_empty(), "positions.txt 里没有这些放置配置：{missing:?}");

    let data = WorldgenData::open(&jar()).unwrap();
    let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
    let generator = ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), 0).unwrap();
    // 每个线程一次领一段，段号留着，最后按文件里的次序报
    let (next_section, wrong) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| {
                while let Some((i, (chunk, places))) = Some(next_section.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, sections.get(i)?))) {
                    let found = compare_section(&generator, *chunk, places);
                    wrong.lock().unwrap().extend(found.into_iter().map(|line| (i, line)));
                }
            });
        }
    });
    let mut wrong = wrong.into_inner().unwrap();
    wrong.sort_by_key(|(i, _)| *i);
    let total: usize = sections.iter().map(|(_, places)| places.len()).sum();
    let lines: Vec<String> = wrong.into_iter().map(|(_, line)| line).collect();
    assert!(lines.is_empty(), "{total} 行里 {} 行不对：\n{}", lines.len(), lines.join("\n"));
}

/// 铺好一段的地形，逐行比；返回不对的行。
fn compare_section(generator: &ChunkGenerator, [cx, cz]: [i32; 2], places: &[Place]) -> Vec<String> {
    let around: [[i32; 2]; 9] = std::array::from_fn(|i| [cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1]);
    let chunks = around.map(|[x, z]| Arc::new(FeatureChunk::new(features(), &generator.generate(x, z)).unwrap()));
    let biomes: HashMap<[i32; 2], _> = around.iter().map(|&[x, z]| ([x, z], generator.chunk_biomes(x, z))).collect();
    let biome = |qx: i32, qy: i32, qz: i32| match biomes.get(&[qx >> 2, qz >> 2]) {
        // 区块里的群系查询和原版一样把高度夹在世界范围内
        Some(chunk) => chunk.get(qx, qy.clamp(-16, 79), qz),
        None => generator.noise_biome(qx, qy, qz),
    };
    let mut wrong = Vec::new();
    for place in places {
        let actual = features().placed_feature(&place.name).map(|placed| {
            let mut region = Region::new(features(), chunks.clone(), 0, SEA_LEVEL, &biome);
            let mut random = WorldgenRandom::new(place.seed);
            let origin = BlockPos::new(cx * 16, MIN_Y, cz * 16);
            let positions: Vec<[i32; 3]> = placed.positions(features(), &mut region, &mut random, origin).iter().map(|p| [p.x, p.y, p.z]).collect();
            (positions, random.next_long())
        });
        let actual = match actual {
            Ok((positions, next)) if positions == place.positions && next == place.next => continue,
            Ok((positions, next)) => {
                let same = positions.iter().zip(&place.positions).take_while(|(a, e)| a == e).count();
                format!("{}（前 {same} 个位置相同）", show(&positions, next))
            }
            Err(e) => format!("解析失败：{e}"),
        };
        let expected = show(&place.positions, place.next);
        wrong.push(format!("区块 ({cx}, {cz}) {} 种子 {}：\n  期望 {expected}\n  实际 {actual}", place.name, place.seed));
    }
    wrong
}

// 场景：官方 jar 全部读得进来
#[test]
fn jar_parses() {
    let mut names = BTreeSet::new();
    for biome in overworld_biomes() {
        let steps = features().biome_features(biome).unwrap_or_else(|| panic!("没有群系 {} 的地物清单", biome.name()));
        names.extend(steps.iter().flatten().filter(|name| !is_underground(name)).cloned());
    }
    assert!(!names.is_empty(), "地物清单是空的");
    let expected = expected_order().iter().filter(|(_, _, skip)| !skip).count();
    assert_eq!(names.len(), expected, "地表的放置配置个数和 order.txt 不一样");
    let wrong: Vec<String> = names.iter().filter_map(|name| features().placed_feature(name).err().map(|e| format!("{name}：{e}"))).collect();
    assert!(wrong.is_empty(), "{} 个里 {} 个解析失败：\n{}", names.len(), wrong.len(), wrong.join("\n"));
    // 别的测试也在用这份数据，可能碰到不在清单里的地物，所以另读一份
    let own = FeatureData::open(&jar()).unwrap();
    names.iter().for_each(|name| _ = own.placed_feature(name).unwrap());
    assert_eq!(own.undone(), [], "地表的地物用到了不做的类型");
}
