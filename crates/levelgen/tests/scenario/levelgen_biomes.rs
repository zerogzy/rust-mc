//! 规格 levelgen-biomes 的场景测试。对照数据见 tests/data/README.md，全部要求完全相等。

use levelgen::*;
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/");

fn text(name: &str) -> String {
    std::fs::read_to_string(format!("{DATA}{name}")).unwrap_or_else(|e| panic!("读不了 {DATA}{name}：{e}"))
}

/// chunks.zip 里的一个文件，没有就失败。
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

fn data() -> &'static WorldgenData {
    static D: OnceLock<WorldgenData> = OnceLock::new();
    D.get_or_init(|| {
        let jar = assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它");
        WorldgenData::open(&jar).unwrap()
    })
}

/// chunks.txt 的每一行：种子、cx、cz。
fn chunks() -> Vec<(i64, i32, i32)> {
    let list: Vec<_> = text("chunks.txt")
        .lines()
        .map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f[0].parse().unwrap(), f[1].parse().unwrap(), f[2].parse().unwrap())
        })
        .collect();
    assert!(!list.is_empty(), "chunks.txt 是空的");
    list
}

/// 每个种子一个生成器（完整取法），几条测试共用。
fn generator(seed: i64) -> &'static ChunkGenerator {
    static G: OnceLock<HashMap<i64, ChunkGenerator>> = OnceLock::new();
    let all = G.get_or_init(|| {
        let mut m = HashMap::new();
        for (seed, ..) in chunks() {
            m.entry(seed).or_insert_with(|| {
                let settings = data().noise_settings("overworld").unwrap();
                ChunkGenerator::new(data(), settings, MultiNoiseBiomeSource::overworld(), seed).unwrap()
            });
        }
        m
    });
    all.get(&seed).unwrap_or_else(|| panic!("chunks.txt 里没有种子 {seed}"))
}

/// biomes.txt 里 `quart` 或 `block` 的行：种子、三个坐标、群系。
fn points(kind: &str) -> Vec<(i64, [i32; 3], String)> {
    let list: Vec<_> = text("biomes.txt")
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|f| f.first() == Some(&kind))
        .map(|f| {
            assert_eq!(f.len(), 6, "biomes.txt 的行格式不对：{f:?}");
            (f[1].parse().unwrap(), [2, 3, 4].map(|i| f[i].parse().unwrap()), f[5].to_string())
        })
        .collect();
    assert!(!list.is_empty(), "biomes.txt 里没有 {kind} 行");
    list
}

/// 有不一致就失败：总数加前几处。
fn check(what: &str, total: usize, bad: &[String]) {
    assert!(total > 0, "{what}：一条都没比");
    assert!(bad.is_empty(), "{what}：{total} 处里 {} 处不一致，前几处：\n{}", bad.len(), bad[..bad.len().min(8)].join("\n"));
}

/// 对照数据里一个区块的群系，按 [z][x][qy + 16]。
fn expected_biomes(seed: i64, cx: i32, cz: i32) -> Vec<Vec<&'static str>> {
    let name = format!("{seed}/{cx}_{cz}/biomes.txt");
    let mut lines = zipped(&name).lines();
    let palette: Vec<&str> = lines.next().unwrap().split_whitespace().collect();
    let columns: Vec<Vec<&str>> = lines.map(|l| l.split_whitespace().map(|i| palette[i.parse::<usize>().unwrap()]).collect()).collect();
    assert!(columns.len() == 16 && columns.iter().all(|c| c.len() == 96), "{name} 不是 16 行、每行 96 格");
    columns
}

// 场景：气候参数表
#[test]
fn climate_parameter_table() {
    let expected: Vec<&str> = zipped("biome_parameters.txt").lines().collect();
    let source = MultiNoiseBiomeSource::overworld();
    let actual: Vec<String> = source
        .parameters()
        .iter()
        .map(|(p, biome)| {
            let space: Vec<String> = p.space.iter().flatten().map(i64::to_string).collect();
            format!("{} {} {}", biome.name(), space.join(" "), p.offset)
        })
        .collect();
    let bad: Vec<String> =
        expected.iter().zip(&actual).enumerate().filter(|(_, (e, a))| *e != a).map(|(i, (e, a))| format!("第 {i} 项：期望 {e}，实际 {a}")).collect();
    check("主世界参数表", expected.len(), &bad);
    assert_eq!(actual.len(), expected.len(), "参数表的项数");
}

// 场景：单点查群系
#[test]
fn single_point_biome() {
    let list = points("quart");
    assert!(list.iter().any(|(_, [_, y, _], _)| *y < 0), "对照数据里没有地下的点");
    assert!(list.iter().any(|(_, [x, _, z], _)| *x < 0 && *z < 0), "对照数据里没有负坐标的点");
    assert!(list.iter().any(|(_, [x, ..], _)| x.abs() > 100_000), "对照数据里没有远处的点");
    let mut bad = Vec::new();
    for (seed, [x, y, z], expected) in &list {
        let actual = generator(*seed).noise_biome(*x, *y, *z).name();
        if actual != expected {
            bad.push(format!("种子 {seed} 四分之一格 ({x}, {y}, {z})：期望 {expected}，实际 {actual}"));
        }
    }
    check("单点查群系", list.len(), &bad);
}

// 场景：整个区块的群系
#[test]
fn whole_chunk_biomes() {
    let list = chunks();
    let compare = |&(seed, cx, cz): &(i64, i32, i32)| {
        let expected = expected_biomes(seed, cx, cz);
        let actual = generator(seed).chunk_biomes(cx, cz);
        let mut bad = Vec::new();
        for (i, column) in expected.iter().enumerate() {
            let (qx, qz) = (cx * 4 + i as i32 % 4, cz * 4 + i as i32 / 4);
            for (qy, e) in (-16..).zip(column) {
                let a = actual.get(qx, qy, qz).name();
                if a != *e {
                    bad.push(format!("种子 {seed} 区块 ({cx}, {cz}) 四分之一格 ({qx}, {qy}, {qz})：期望 {e}，实际 {a}"));
                }
            }
        }
        bad
    };
    let bad: Vec<String> = std::thread::scope(|s| {
        let threads: Vec<_> =
            list.chunks(list.len().div_ceil(4)).map(|part| s.spawn(move || part.iter().flat_map(compare).collect::<Vec<_>>())).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    check("整个区块的群系", list.len() * 16 * 96, &bad);
}

// 场景：方块位置的群系
#[test]
fn block_position_biome() {
    let list = points("block");
    // 有些点放大后的群系和它所在的四分之一格不同，才说明比到了边界上的扰动
    let disturbed = list.iter().filter(|(seed, [x, y, z], biome)| {
        let column = &expected_biomes(*seed, x >> 4, z >> 4)[(((z >> 2) & 3) * 4 + ((x >> 2) & 3)) as usize];
        column[((y >> 2) + 16) as usize] != biome
    });
    assert!(disturbed.count() > 0, "对照数据里没有落在群系边界上的点");
    let mut bad = Vec::new();
    for (seed, [x, y, z], expected) in &list {
        let actual = generator(*seed).biome(*x, *y, *z).name();
        if actual != expected {
            bad.push(format!("种子 {seed} 方块 ({x}, {y}, {z})：期望 {expected}，实际 {actual}"));
        }
    }
    check("方块位置的群系", list.len(), &bad);
}

// 场景：某处是否下雪
#[test]
fn cold_enough_to_snow() {
    let all = text("biomes.txt");
    let list: Vec<Vec<&str>> = all.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).filter(|f| f.first() == Some(&"cold")).collect();
    for (biome, why) in [("minecraft:frozen_ocean", "冰冻海洋"), ("minecraft:jagged_peaks", "高山")] {
        assert!(list.iter().any(|f| f[1] == biome), "对照数据里没有{why}（{biome}）");
    }
    // 同一个群系里两种结果都有，才说明比到了高度和噪声的修正
    for biome in ["minecraft:frozen_ocean", "minecraft:windswept_hills"] {
        for v in ["true", "false"] {
            assert!(list.iter().any(|f| f[1] == biome && f[5] == v), "对照数据里 {biome} 没有结果是 {v} 的位置");
        }
    }
    let mut biomes: HashMap<&str, Biome> = HashMap::new();
    let mut bad = Vec::new();
    for f in &list {
        let [x, y, z] = [2, 3, 4].map(|i| f[i].parse::<i32>().unwrap());
        let expected: bool = f[5].parse().unwrap();
        let actual = biomes.entry(f[1]).or_insert_with(|| data().biome(f[1]).unwrap()).cold_enough_to_snow(x, y, z, 63);
        if actual != expected {
            bad.push(format!("{} ({x}, {y}, {z})：期望 {expected}，实际 {actual}", f[1]));
        }
    }
    check("某处是否下雪", list.len(), &bad);
}
