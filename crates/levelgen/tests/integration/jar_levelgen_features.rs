//! 规格 levelgen-features 里地物本身的场景测试，要读官方 jar。对照数据见 tests/data/features/README.md，全部要求完全相等。

use levelgen::feature::*;
use levelgen::*;
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const ZIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/features/features.zip");
const MIN_Y: i32 = -64;
const HEIGHT: i32 = 384;
const SEA_LEVEL: i32 = 63;
const THREADS: usize = 4;

/// 改动：世界坐标 [x, y, z] -> 状态。
type Changes = BTreeMap<[i32; 3], State>;

// ---------- 公用的数据 ----------

fn jar() -> &'static Path {
    static J: OnceLock<PathBuf> = OnceLock::new();
    J.get_or_init(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"))
}

fn features() -> &'static Arc<FeatureData> {
    static F: OnceLock<Arc<FeatureData>> = OnceLock::new();
    F.get_or_init(|| Arc::new(FeatureData::open(jar()).unwrap()))
}

/// features.zip 里的全部文件，按名字排。
fn files() -> &'static BTreeMap<String, String> {
    static FILES: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    FILES.get_or_init(|| {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(ZIP).expect("打不开 features.zip")).expect("features.zip 不是有效的 zip");
        (0..zip.len())
            .map(|i| {
                let mut entry = zip.by_index(i).unwrap();
                let mut s = String::new();
                entry.read_to_string(&mut s).unwrap();
                (entry.name().to_string(), s)
            })
            .collect()
    })
}

/// 对照数据的一行改动，坐标加上原点。
fn read_changes(line: &str, [ox, oz]: [i32; 2], out: &mut Changes) -> Result<(), String> {
    let mut words = line.split_whitespace();
    let name = words.next().ok_or("对照数据里有空行")?;
    let state = State::by_name(name).ok_or_else(|| format!("State::by_name 不认识 {name}"))?;
    for word in words {
        let p: Vec<i32> = word.split(',').map(|n| n.parse().unwrap()).collect();
        assert!(out.insert([p[0] + ox, p[1], p[2] + oz], state).is_none(), "对照数据里同一格出现两次：{line}");
    }
    Ok(())
}

// ---------- 比较和报告 ----------

/// 逐格比改动，不一致时给出总数和前几处。
fn differences(expected: &Changes, actual: &Changes) -> Option<String> {
    let all: BTreeSet<_> = expected.keys().chain(actual.keys()).collect();
    let wrong: Vec<_> = all.into_iter().filter(|p| expected.get(*p) != actual.get(*p)).collect();
    if wrong.is_empty() {
        return None;
    }
    let name = |s: Option<&State>| s.map_or("没改动".to_string(), |s| s.name());
    let first: Vec<String> =
        wrong.iter().take(4).map(|p| format!("      {p:?}：期望 {}，实际 {}", name(expected.get(*p)), name(actual.get(*p)))).collect();
    Some(format!("期望改 {} 格，实际改 {} 格，{} 处不一致，前几处：\n{}", expected.len(), actual.len(), wrong.len(), first.join("\n")))
}

fn region_changes(region: &Region) -> Changes {
    region.changes().into_iter().map(|(p, s)| ([p.x, p.y, p.z], s)).collect()
}

/// 实现里 panic 也只算这一处失败，后面的接着跑。
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|e: Box<dyn Any + Send>| {
        let text = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
        Err(format!("panic：{}", text.unwrap_or_default()))
    })
}

/// 多线程跑完全部，结果按原来的次序。几条测试会同时跑，用一把锁保证合起来不超过 4 个线程。
fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let next = AtomicUsize::new(0);
    let results: Vec<OnceLock<R>> = items.iter().map(|_| OnceLock::new()).collect();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            let (next, f, sender) = (&next, &f, sender.clone());
            s.spawn(move || {
                while let Some((i, item)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, items.get(i)?))) {
                    sender.send((i, f(item))).unwrap();
                }
            });
        }
    });
    drop(sender);
    for (i, r) in receiver {
        assert!(results[i].set(r).is_ok());
    }
    results.into_iter().map(|r| r.into_inner().unwrap()).collect()
}

/// `results`：每个文件的全部失败（空的就是通过）。
fn report(what: &str, results: &[(&str, Vec<String>)]) {
    let failed: Vec<_> = results.iter().filter(|(_, bad)| !bad.is_empty()).collect();
    let text: Vec<String> = failed
        .iter()
        .map(|(file, bad)| format!("{file}：{} 段失败，前几段：\n    {}", bad.len(), bad[..bad.len().min(2)].join("\n    ")))
        .collect();
    assert!(failed.is_empty(), "{what}：{} 个文件里 {} 个失败\n{}", results.len(), failed.len(), text.join("\n"));
}

// ---------- 人造地形上的单个地物 ----------

/// 地形和它的群系。
const TERRAINS: [(&str, &str); 8] = [
    ("grass", "minecraft:plains"),
    ("hills", "minecraft:forest"),
    ("sand", "minecraft:desert"),
    ("ocean", "minecraft:warm_ocean"),
    ("swamp", "minecraft:swamp"),
    ("snow", "minecraft:snowy_plains"),
    ("ice", "minecraft:frozen_ocean"),
    ("cliff", "minecraft:jungle"),
];

/// 照抄 tools/地物导出/Dump.java 的 terrain：(x, y, z) 处的方块名。
fn terrain(kind: &str, x: i32, y: i32, z: i32) -> &'static str {
    if y < 0 {
        return "minecraft:stone";
    }
    if kind == "ocean" || kind == "ice" {
        let floor = 44 + (((x >> 3) + (z >> 3)) & 3);
        return if y < floor - 3 {
            "minecraft:stone"
        } else if y <= floor {
            if ((x >> 2) + (z >> 2)) & 1 == 0 {
                "minecraft:sand"
            } else if (z >> 2) & 1 == 0 {
                "minecraft:dirt"
            } else {
                "minecraft:gravel"
            }
        } else if kind == "ice" && (x & 7) < 3 && (z & 7) < 3 && (55..=64).contains(&y) {
            "minecraft:packed_ice"
        } else if y < 63 {
            "minecraft:water"
        } else {
            "minecraft:air"
        };
    }
    let top = match kind {
        "hills" => 62 + (((x >> 2) + (z >> 2)) & 3),
        "swamp" if ((x >> 2) + (z >> 2)) & 1 == 0 => 62,
        "swamp" => 60,
        "cliff" if (x & 15) < 4 => 80,
        _ => 63,
    };
    if y > top {
        return if y < 63 && kind == "swamp" { "minecraft:water" } else { "minecraft:air" };
    }
    if y < top - 3 || kind == "cliff" && top == 80 {
        return "minecraft:stone";
    }
    match kind {
        "sand" => "minecraft:sand",
        "snow" => "minecraft:snow_block",
        "swamp" if top == 60 => {
            if (z >> 2) & 2 == 0 {
                "minecraft:mud"
            } else {
                "minecraft:dirt"
            }
        }
        "cliff" if y == top => {
            if (z >> 2) & 1 == 0 {
                "minecraft:podzol"
            } else {
                "minecraft:mycelium"
            }
        }
        "cliff" => "minecraft:dirt",
        _ if y == top => "minecraft:grass_block",
        _ => "minecraft:dirt",
    }
}

struct Terrain {
    chunks: [Arc<FeatureChunk>; 9],
    biome: BiomeKey,
}

/// 每种地形只建一次。
fn terrains() -> &'static HashMap<&'static str, Terrain> {
    static T: OnceLock<HashMap<&'static str, Terrain>> = OnceLock::new();
    T.get_or_init(|| {
        let build = |kind: &'static str| {
            std::array::from_fn(|i| {
                let (cx, cz) = (i as i32 % 3 - 1, i as i32 / 3 - 1);
                let mut states: HashMap<&'static str, State> = HashMap::new();
                // 原版只填到 80，上面是空的
                let block = |x: i32, y: i32, z: i32| {
                    if y > 80 {
                        return State::AIR;
                    }
                    let name = terrain(kind, cx * 16 + x, y, cz * 16 + z);
                    *states.entry(name).or_insert_with(|| State::by_name(name).unwrap_or_else(|| panic!("不认识 {name}")))
                };
                Arc::new(FeatureChunk::from_fn(features(), [cx, cz], MIN_Y, HEIGHT, block))
            })
        };
        TERRAINS.iter().map(|&(kind, biome)| (kind, Terrain { chunks: build(kind), biome: BiomeKey::of(biome) })).collect()
    })
}

/// 对照数据的一段。
struct Case<'a> {
    head: &'a str,
    lines: Vec<&'a str>,
}

fn cases(text: &str) -> Vec<Case<'_>> {
    let mut out: Vec<Case> = Vec::new();
    for line in text.lines() {
        if line.starts_with("place ") {
            out.push(Case { head: line, lines: Vec::new() });
        } else {
            out.last_mut().expect("文件要以 place 开头").lines.push(line);
        }
    }
    out
}

/// 重放一段，返回不一致的说明。
fn replay(feature: &ConfiguredFeature, case: &Case) -> Result<(), String> {
    let f: Vec<&str> = case.head.split_whitespace().collect();
    assert_eq!(f.len(), 7, "段头的格式不对：{}", case.head);
    let [x, y, z] = [2, 3, 4].map(|i| f[i].parse::<i32>().unwrap());
    let (seed, placed): (i64, bool) = (f[5].parse().unwrap(), f[6].parse().unwrap());
    let mut expected = Changes::new();
    for line in &case.lines {
        read_changes(line, [0, 0], &mut expected)?;
    }
    let ground = &terrains()[f[1]];
    let biome = |_: i32, _: i32, _: i32| ground.biome;
    let mut region = Region::new(features(), ground.chunks.clone(), 0, SEA_LEVEL, &biome).with_random(RandomSource::xoroshiro(seed));
    let actual = feature.place(features(), &mut region, &mut WorldgenRandom::new(seed), BlockPos::new(x, y, z));
    let mut bad = Vec::new();
    if actual != placed {
        bad.push(format!("放没放成：期望 {placed}，实际 {actual}"));
    }
    bad.extend(differences(&expected, &region_changes(&region)));
    if bad.is_empty() { Ok(()) } else { Err(bad.join("；")) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Group {
    Trees,
    PlantsAndSmall,
    InWater,
    SnowAndIce,
}

/// 每个 single 文件归哪一条测试，按官方 jar 里的类型和名字分；每个文件恰好归一条。
fn groups() -> &'static BTreeMap<&'static str, Group> {
    static G: OnceLock<BTreeMap<&'static str, Group>> = OnceLock::new();
    G.get_or_init(|| {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(jar()).unwrap()).unwrap();
        let mut group = |name: &str| {
            let mut json = String::new();
            let path = format!("data/minecraft/worldgen/feature/{name}.json");
            zip.by_name(&path).unwrap_or_else(|e| panic!("官方 jar 里没有 {path}：{e}")).read_to_string(&mut json).unwrap();
            let json: serde_json::Value = serde_json::from_str(&json).unwrap();
            let kind = json["type"].as_str().unwrap_or_else(|| panic!("{path} 没有 type"));
            match kind.trim_start_matches("minecraft:") {
                "tree" | "fallen_tree" => Group::Trees,
                "spike" | "iceberg" | "blue_ice" | "freeze_top_layer" => Group::SnowAndIce,
                k if k == "disk" || k.starts_with("coral_") => Group::InWater,
                _ if ["kelp", "seagrass", "sea_pickle", "coral"].iter().any(|w| name.contains(w)) => Group::InWater,
                _ => Group::PlantsAndSmall,
            }
        };
        files().keys().filter_map(|f| f.strip_prefix("single/")?.strip_suffix(".txt")).map(|name| (name, group(name))).collect()
    })
}

/// 重放一类的全部文件；至少要有这么多个文件和这么多段有改动的，免得分类或数据出错时空跑。
fn single(group: Group, least_files: usize, least_changed: usize) {
    let single_files = files().keys().filter(|f| f.starts_with("single/")).count();
    assert_eq!(groups().len(), single_files, "有 single 文件没归进任何一类");
    let names: Vec<&str> = groups().iter().filter(|(_, g)| **g == group).map(|(n, _)| *n).collect();
    let text = |name: &str| files()[&format!("single/{name}.txt")].as_str();
    let changed: usize = names.iter().map(|n| cases(text(n)).iter().filter(|c| !c.lines.is_empty()).count()).sum();
    assert!(names.len() >= least_files, "{group:?} 只有 {} 个文件，至少要 {least_files} 个", names.len());
    assert!(changed >= least_changed, "{group:?} 只有 {changed} 段有改动，至少要 {least_changed} 段");
    // 地形先建好，建不出来不算某个地物的失败
    terrains();
    let results = parallel(&names, |name| {
        let cases = cases(text(name));
        assert!(!cases.is_empty(), "single/{name}.txt 是空的");
        let bad = match guarded(|| features().feature(&format!("minecraft:{name}")).map_err(|e| format!("解析出错：{e}"))) {
            Err(e) => vec![e],
            Ok(feature) => {
                let one = |case: &Case| guarded(|| replay(&feature, case)).err().map(|e| format!("[{}] {e}", case.head));
                cases.iter().filter_map(one).collect()
            }
        };
        (*name, bad)
    });
    report(&format!("{group:?}"), &results);
}

// 场景：树
#[test]
fn trees() {
    single(Group::Trees, 50, 1200);
}

// 场景：花草和其他小块
#[test]
fn plants_and_small() {
    for name in ["sculk_patch_deep_dark", "sculk_patch_ancient_city"] {
        let path = format!("single/{name}.txt");
        let text = files().get(&path).unwrap_or_else(|| panic!("缺少 {path}"));
        assert_eq!(cases(text).len(), 32, "{path} 的用例数");
        assert_eq!(groups().get(name), Some(&Group::PlantsAndSmall), "{path} 要在本测试重放");
    }
    single(Group::PlantsAndSmall, 80, 1000);
}

// 场景：水里的
#[test]
fn in_water() {
    single(Group::InWater, 17, 300);
}

// 场景：雪和冰
#[test]
fn snow_and_ice() {
    single(Group::SnowAndIce, 5, 50);
}

// ---------- 真实地形上的整套装饰 ----------

/// 铺好地表、没装饰过的一个区块和它的群系。
struct Ground {
    chunk: Arc<FeatureChunk>,
    biomes: ChunkBiomes,
}

type Pos = (i64, i32, i32);

/// 底层取法（去掉洞穴）的生成器，每个种子一个。
fn generator(seed: i64) -> &'static ChunkGenerator {
    static G: OnceLock<HashMap<i64, ChunkGenerator>> = OnceLock::new();
    let all = G.get_or_init(|| {
        let data = WorldgenData::open(jar()).unwrap();
        let seeds: BTreeSet<i64> = files().keys().filter(|f| !f.starts_with("single/")).map(|f| parse_name(f).0).collect();
        let build = |seed| {
            let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
            (seed, ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), seed).unwrap())
        };
        seeds.into_iter().map(build).collect()
    });
    &all[&seed]
}

/// 按需生成，几条测试共用。
fn ground(pos: Pos) -> Arc<Ground> {
    type Slot = Arc<OnceLock<Arc<Ground>>>;
    static CACHE: Mutex<BTreeMap<Pos, Slot>> = Mutex::new(BTreeMap::new());
    let slot = CACHE.lock().unwrap_or_else(|e| e.into_inner()).entry(pos).or_default().clone();
    slot.get_or_init(|| {
        let (seed, cx, cz) = pos;
        let generator = generator(seed);
        let chunk = generator.generate(cx, cz);
        assert_eq!((chunk.min_y(), chunk.height()), (MIN_Y, HEIGHT), "区块的高度范围");
        Arc::new(Ground { chunk: Arc::new(FeatureChunk::new(features(), &chunk).unwrap()), biomes: generator.chunk_biomes(cx, cz) })
    })
    .clone()
}

fn decorator() -> &'static Decorator {
    static D: OnceLock<Decorator> = OnceLock::new();
    D.get_or_init(|| {
        let mut biomes: Vec<BiomeKey> = Vec::new();
        for (_, biome) in MultiNoiseBiomeSource::overworld().parameters() {
            if biomes.iter().all(|b| b.name() != biome.name()) {
                biomes.push(*biome);
            }
        }
        Decorator::new(features().clone(), &biomes).unwrap()
    })
}

/// "decorate/<种子>/<cx>_<cz>_<群系>.txt" 的种子和区块。
fn parse_name(file: &str) -> Pos {
    let parts: Vec<&str> = file.split('/').collect();
    let mut chunk = parts[2].splitn(3, '_').map(|n| n.parse::<i32>());
    (parts[1].parse().unwrap(), chunk.next().unwrap().unwrap(), chunk.next().unwrap().unwrap())
}

/// 3×3 个区块的坐标，次序同 `Region::new`（z 从小到大，同一个 z 里 x 从小到大）。
fn around(cx: i32, cz: i32) -> [[i32; 2]; 9] {
    std::array::from_fn(|i| [cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1])
}

/// 在给的 3×3 个区块上装饰中间那个，返回改动和改完的区块。
fn decorate((seed, cx, cz): Pos, chunks: [Arc<FeatureChunk>; 9]) -> (Changes, [Arc<FeatureChunk>; 9]) {
    let grounds: HashMap<[i32; 2], Arc<Ground>> = around(cx, cz).map(|[x, z]| ([x, z], ground((seed, x, z)))).into();
    let (low, high) = (MIN_Y >> 2, (MIN_Y + HEIGHT) >> 2);
    let biome = |qx: i32, qy: i32, qz: i32| match grounds.get(&[qx >> 2, qz >> 2]) {
        // 高度超出世界的取最近的一格，和原版的区块一样
        Some(g) => g.biomes.get(qx, qy.clamp(low, high - 1), qz),
        None => generator(seed).noise_biome(qx, qy, qz),
    };
    let mut present: BTreeMap<&str, BiomeKey> = BTreeMap::new();
    for (&[x, z], g) in &grounds {
        for i in 0..16 * (high - low) {
            let key = g.biomes.get(x * 4 + (i & 3), low + (i >> 4), z * 4 + (i >> 2 & 3));
            present.insert(key.name(), key);
        }
    }
    let mut region = Region::new(features(), chunks, seed, SEA_LEVEL, &biome);
    decorator().decorate(&mut region, cx, cz, present.into_values());
    (region_changes(&region), region.into_chunks())
}

/// 跑一类文件，`actual` 给出一个中心区块的改动（世界坐标）。
fn whole_chunks(prefix: &str, actual: impl Fn(Pos) -> Changes + Sync) {
    let names: Vec<&str> = files().keys().map(String::as_str).filter(|f| f.starts_with(prefix)).collect();
    // 这几样建不出来就整条失败，不必每个文件报一遍
    decorator();
    generator(0);
    let results = parallel(&names, |file| {
        let pos = parse_name(file);
        let one = || {
            let mut expected = Changes::new();
            for line in files()[*file].lines() {
                read_changes(line, [pos.1 * 16, pos.2 * 16], &mut expected)?;
            }
            differences(&expected, &actual(pos)).map_or(Ok(()), Err)
        };
        (*file, guarded(one).err().into_iter().collect())
    });
    report(prefix, &results);
}

// 场景：各种群系的区块
#[test]
fn every_biome() {
    let names: Vec<&String> = files().keys().filter(|f| f.starts_with("decorate/")).collect();
    let changed = names.iter().filter(|f| !files()[**f].is_empty()).count();
    let seeds: BTreeSet<i64> = names.iter().map(|f| parse_name(f).0).collect();
    assert!(names.len() >= 80 && changed >= 75 && seeds.len() == 3, "对照数据不够：{} 个区块，{changed} 个有改动，{} 个种子", names.len(), seeds.len());
    whole_chunks("decorate/", |(seed, cx, cz)| decorate((seed, cx, cz), around(cx, cz).map(|[x, z]| ground((seed, x, z)).chunk.clone())).0);
}

// 场景：相邻区块依次装饰
#[test]
fn neighbors_in_order() {
    let changed = files().iter().filter(|(f, text)| f.starts_with("region/") && !text.is_empty()).count();
    assert_eq!(changed, 3, "对照数据里要有 3 片有改动的区域");
    whole_chunks("region/", |(seed, cx, cz)| {
        let before: BTreeMap<[i32; 2], Arc<FeatureChunk>> =
            (cz - 2..=cz + 2).flat_map(|z| (cx - 2..=cx + 2).map(move |x| [x, z])).map(|[x, z]| ([x, z], ground((seed, x, z)).chunk.clone())).collect();
        let mut now = before.clone();
        for [x, z] in around(cx, cz) {
            let (_, chunks) = decorate((seed, x, z), around(x, z).map(|p| now[&p].clone()));
            now.extend(around(x, z).into_iter().zip(chunks));
        }
        // 最后和装饰前逐格比
        let mut out = Changes::new();
        for ([cx, cz], old) in &before {
            let new = &now[&[*cx, *cz]];
            for i in 0..256 * HEIGHT {
                let (x, y, z) = (i & 15, MIN_Y + (i >> 8), i >> 4 & 15);
                if old.get(x, y, z) != new.get(x, y, z) {
                    out.insert([cx * 16 + x, y, cz * 16 + z], new.get(x, y, z));
                }
            }
        }
        out
    });
}
