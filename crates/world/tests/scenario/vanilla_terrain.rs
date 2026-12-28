//! 场景测试：原版主世界的地形（openspec 变更 vanilla-terrain，specs/vanilla-terrain/spec.md，一个场景一个测试）。
//!
//! - 对照是测试自己用 `levelgen` 算的整列（[`DIRECT`]），不经过 `world::vanilla`。
//! - 平原、沙漠、山地这些地方由测试用 `levelgen` 的群系自己找，找到的先核对确实是那种地形；找不到就失败。
//! - 要本机的官方 26.3 jar，没有就失败。
//!
//! 「执行条件」「每个群系都有气候带」和「模组地物按真正的群系」不在这里。

use levelgen::{BiomeKey, BlockState, Chunk, MultiNoiseBiomeSource, WorldgenData};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, LazyLock};
use world::biome::ColorMaps;
use world::climate::Climate;
use world::generator::{GeneratorContext, Registry};
use world::lod::{LEVELS, TopOverrides, mesh_tile};
use world::log::Capture;
use world::mesh::MODEL_BIT;
use world::terrain_gen::Terrain;
use world::vanilla::block_for;
use world::{AIR, BEDROCK, BlockId, Column, STONE, name_of, reg};

const SEED: i64 = 12345;
const MIN_Y: i32 = -64;
const MAX_Y: i32 = 319;
/// 海面那一格水的 y（原版海平面 63，水填到它下面一格）。
const SEA: i32 = 62;

// ---------------- 数据和生成器 ----------------

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

/// 对照：直接用 `levelgen`，底层取法。
static DIRECT: LazyLock<levelgen::ChunkGenerator> = LazyLock::new(|| {
    let data = WorldgenData::open(&JAR).unwrap();
    let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
    levelgen::ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), SEED).unwrap()
});

/// 被测的：游戏按预设 `minecraft:normal` 建的地形，不放地物（这份规格说的是放地物之前的样子，
/// 地物的场景在 `vanilla_features.rs`）。
static TERRAIN: LazyLock<Terrain> = LazyLock::new(new_terrain);

fn new_terrain() -> Terrain {
    let r = Registry::builtin();
    let mut p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal").clone();
    p.overworld.settings["features"] = false.into();
    let generated = Default::default();
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(&JAR),
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

/// 官方 jar 里的一个文件（不经过 `assets::Jar`：那里会被叠加的材质包盖掉）。
fn jar_file(name: &str) -> Vec<u8> {
    let file = std::fs::File::open(&*JAR).expect("打不开官方 jar");
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).expect("官方 jar 不是有效的 zip");
    let mut out = Vec::new();
    zip.by_name(name).unwrap_or_else(|e| panic!("官方 jar 里没有 {name}：{e}")).read_to_end(&mut out).unwrap();
    out
}

fn jar_json(name: &str) -> Value {
    serde_json::from_slice(&jar_file(name)).unwrap_or_else(|e| panic!("{name} 不是有效的 json：{e}"))
}

// ---------------- 找地方 ----------------

/// 找地方用的格点：世界坐标 (64i + 32, 64j + 32)，i、j 从 −64 到 63，正好是最粗一级远景每一格的中心。
struct Point {
    x: i32,
    z: i32,
    biome: BiomeKey,
}

impl Point {
    fn chunk(&self) -> (i32, i32) {
        (self.x >> 4, self.z >> 4)
    }

    fn is(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.biome.name() == *n)
    }

    fn ocean(&self) -> bool {
        self.biome.name().ends_with("ocean")
    }
}

/// 全部格点的群系（y = 64 附近），离原点近的在前。
static GRID: LazyLock<Vec<Point>> = LazyLock::new(|| {
    let at = |i: i32| i * 64 + 32;
    let mut all: Vec<Point> = (-64..64)
        .flat_map(|j| (-64..64).map(move |i| (at(i), at(j))))
        .map(|(x, z)| Point { x, z, biome: DIRECT.noise_biome(x >> 2, 16, z >> 2) })
        .collect();
    all.sort_by_key(|p| (p.x * p.x + p.z * p.z, p.x, p.z));
    all
});

/// 对照区块每一列最高的实心方块（水不算），下标 x + z*16。
fn tops(c: &Chunk) -> [i32; 256] {
    std::array::from_fn(|i| {
        let solid = |&y: &i32| {
            let b = c.get(i % 16, y, i / 16);
            !b.is_air() && !b.is_fluid()
        };
        (MIN_Y..=MAX_Y).rev().find(solid).expect("一整列都没有实心方块")
    })
}

/// 海面那一格是水的列有几个。
fn wet(c: &Chunk) -> usize {
    (0..256usize).filter(|&i| c.get(i % 16, SEA, i / 16) == BlockState::WATER).count()
}

/// 找到的一个区块，带对照的整列方块。
struct Site {
    what: &'static str,
    cx: i32,
    cz: i32,
    chunk: Chunk,
}

/// 离原点最近的、格点在这些群系里而且形状对的区块。`whole` = 地表整个都要是这些群系。
fn find_site(what: &'static str, biomes: &[&str], whole: bool, shape: impl Fn(&Chunk, &[i32; 256]) -> bool) -> Site {
    let mut tried = 0;
    for p in GRID.iter().filter(|p| p.is(biomes)).take(80) {
        tried += 1;
        let (cx, cz) = p.chunk();
        let chunk = DIRECT.generate(cx, cz);
        let tops = tops(&chunk);
        let here = DIRECT.chunk_biomes(cx, cz);
        let inside = (0..16usize).all(|q| {
            let (x, z) = (q % 4, q / 4);
            let top = tops[(z * 4 + 2) * 16 + x * 4 + 2];
            biomes.contains(&here.get(cx * 4 + x as i32, top >> 2, cz * 4 + z as i32).name())
        });
        if (inside || !whole) && shape(&chunk, &tops) {
            return Site { what, cx, cz, chunk };
        }
    }
    panic!("种子 {SEED} 在原点附近找不到{what}（看了 {tried} 个区块）");
}

/// 平原、沙漠、山地、海边各一个区块；形状在这里就核对过。
static SITES: LazyLock<[Site; 4]> = LazyLock::new(|| {
    let covered = |c: &Chunk, tops: &[i32; 256], name: &str| (0..256usize).filter(|&i| c.get(i % 16, tops[i], i / 16).name() == name).count();
    let relief = |tops: &[i32; 256]| tops.iter().max().unwrap() - tops.iter().min().unwrap();
    [
        // 平原：全是草方块，没有水
        find_site("平原", &["minecraft:plains"], true, |c, t| covered(c, t, "minecraft:grass_block") == 256 && wet(c) == 0),
        // 沙漠：全是沙子，没有水
        find_site("沙漠", &["minecraft:desert"], true, |c, t| covered(c, t, "minecraft:sand") == 256 && wet(c) == 0),
        // 山地：一个区块里高差 16 格以上，最高的到 120
        find_site("山地", &MOUNTAINS, true, |_, t| relief(t) >= 16 && *t.iter().max().unwrap() >= 120),
        // 海边：一部分是水，一部分是高过水面的地
        find_site("海边", &["minecraft:beach"], false, |c, t| wet(c) >= 48 && t.iter().filter(|&&y| y > SEA).count() >= 48),
    ]
});

const MOUNTAINS: [&str; 7] = [
    "minecraft:windswept_hills",
    "minecraft:windswept_gravelly_hills",
    "minecraft:windswept_forest",
    "minecraft:stony_peaks",
    "minecraft:jagged_peaks",
    "minecraft:frozen_peaks",
    "minecraft:snowy_slopes",
];

fn site(what: &str) -> &'static Site {
    SITES.iter().find(|s| s.what == what).unwrap()
}

/// 离原点最近的、从 y = 60 到 203 整个区块都是这个群系的区块：不会碰上地下的群系和边界。
fn pure_chunk(biome: &str) -> (i32, i32) {
    let pure = |&(cx, cz): &(i32, i32)| {
        let here = DIRECT.chunk_biomes(cx, cz);
        (0..16).all(|q| (15..=50).all(|qy| here.get(cx * 4 + q % 4, qy, cz * 4 + q / 4).name() == biome))
    };
    GRID.iter().filter(|p| p.is(&[biome])).map(Point::chunk).find(pure).unwrap_or_else(|| panic!("种子 {SEED} 在原点附近找不到整个是 {biome} 的区块"))
}

/// 被测的地形生成这些列，四个线程一起算。
fn columns(list: &[(i32, i32)]) -> HashMap<(i32, i32), Arc<Column>> {
    let one = |&(cx, cz): &(i32, i32)| ((cx, cz), TERRAIN.column(cx, cz, 0).expect("原版地形不用等数据"));
    std::thread::scope(|s| {
        let threads: Vec<_> = list.chunks(list.len().div_ceil(4)).map(|part| s.spawn(move || part.iter().map(one).collect::<Vec<_>>())).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

fn fluid(id: BlockId) -> bool {
    reg().state(id).fluid != 0
}

// ---------------- 原版主世界的方块 ----------------

/// 规格的对照表：同名，只有深板岩是石头。
fn expected_name(name: &str) -> &str {
    if name == "minecraft:deepslate" { "minecraft:stone" } else { name }
}

/// vanilla-terrain / 原版主世界的方块 / 和直接算的一致
#[test]
fn same_as_levelgen() {
    let mut names: HashMap<BlockId, String> = HashMap::new();
    for s in SITES.iter() {
        let c = TERRAIN.column(s.cx, s.cz, 0).expect("原版地形不用等数据");
        assert_eq!((c.height.min_y(), c.height.max_y()), (MIN_Y, MAX_Y), "{}：列的高度", s.what);
        assert_eq!((s.chunk.min_y(), s.chunk.height()), (MIN_Y, MAX_Y - MIN_Y + 1), "{}：对照的高度", s.what);
        let (mut wrong, mut first) = (0, Vec::new());
        for y in MIN_Y..=MAX_Y {
            for i in 0..256 {
                let (x, z) = (i % 16, i / 16);
                let id = c.get(x, y, z);
                let actual = names.entry(id).or_insert_with(|| name_of(id)).as_str();
                let want = expected_name(s.chunk.get(x, y, z).name());
                if actual != want {
                    wrong += 1;
                    if first.len() < 8 {
                        first.push(format!("({x}, {y}, {z})：要 {want}，是 {actual}"));
                    }
                }
            }
        }
        assert!(wrong == 0, "{} 区块 ({}, {}) 有 {wrong} 格不一样：\n{}", s.what, s.cx, s.cz, first.join("\n"));
    }
}

/// vanilla-terrain / 原版主世界的方块 / 基岩底
#[test]
fn bedrock_floor() {
    for s in SITES.iter() {
        let c = TERRAIN.column(s.cx, s.cz, 0).expect("原版地形不用等数据");
        let count = |y: i32, id: BlockId| (0..256usize).filter(|&i| c.get(i % 16, y, i / 16) == id).count();
        assert_eq!(count(-64, BEDROCK), 256, "{}：y = −64 要整层是基岩", s.what);
        for y in -63..=-60 {
            let (bedrock, stone) = (count(y, BEDROCK), count(y, STONE));
            assert!(bedrock > 0 && stone > 0 && bedrock + stone == 256, "{}：y = {y} 有 {bedrock} 格基岩、{stone} 格石头，要两种都有、没有别的", s.what);
        }
        for y in -59..=MAX_Y {
            assert_eq!(count(y, BEDROCK), 0, "{}：y = {y} 不该有基岩", s.what);
        }
    }
}

/// vanilla-terrain / 原版主世界的方块 / 和生成次序无关
#[test]
fn independent_of_order() {
    // 海边那一片：有水、有沙子、有草
    let s = site("海边");
    let list: Vec<(i32, i32)> = (0..16).map(|i| (s.cx - 2 + i % 4, s.cz - 2 + i / 4)).collect();
    // 两份新的地形，谁也用不上谁留着的群系
    let (first, second) = (new_terrain(), new_terrain());
    let ordered: Vec<Arc<Column>> = list.iter().map(|&(x, z)| first.column(x, z, 0).unwrap()).collect();

    let (next, start) = (AtomicUsize::new(0), Barrier::new(8));
    let reversed: HashMap<usize, Arc<Column>> = std::thread::scope(|scope| {
        let work = || {
            start.wait();
            let mut done = Vec::new();
            loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                if k >= list.len() {
                    return done;
                }
                let i = list.len() - 1 - k;
                done.push((i, second.column(list[i].0, list[i].1, 0).unwrap()));
            }
        };
        let threads: Vec<_> = (0..8).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });

    assert_eq!(reversed.len(), 16, "每个区块都要生成到");
    for (i, a) in ordered.iter().enumerate() {
        let b = &reversed[&i];
        for y in MIN_Y..=MAX_Y {
            for k in 0..256 {
                let (x, z) = (k % 16, k / 16);
                assert_eq!(a.get(x, y, z), b.get(x, y, z), "区块 {:?} 的 ({x}, {y}, {z})", list[i]);
            }
        }
    }
}

// ---------------- 方块对照表 ----------------

/// 一个方块状态的名字：直接写名字，或者 `{id, properties}`。
fn state_name(v: &Value) -> String {
    let name = v.as_str().or_else(|| v["id"].as_str()).unwrap_or_else(|| panic!("不认识的方块写法 {v}"));
    if name.contains(':') { name.into() } else { format!("minecraft:{name}") }
}

/// 走一遍地表规则（含引用的文件），收集用到的方块。碰到不认识的规则就失败，免得漏掉方块。
fn rule_blocks(rule: &Value, seen: &mut BTreeSet<String>, out: &mut BTreeSet<String>) {
    if let Some(name) = rule.as_str() {
        let path = name.strip_prefix("minecraft:").unwrap_or(name);
        if seen.insert(path.into()) {
            rule_blocks(&jar_json(&format!("data/minecraft/worldgen/material_rule/{path}.json")), seen, out);
        }
        return;
    }
    match rule["type"].as_str() {
        Some("minecraft:block") => _ = out.insert(state_name(&rule["result_state"])),
        Some("minecraft:sequence") => rule["sequence"].as_array().unwrap().iter().for_each(|r| rule_blocks(r, seen, out)),
        Some("minecraft:condition") => rule_blocks(&rule["then_run"], seen, out),
        Some("minecraft:ore_vein") => out.extend(["ore_block", "raw_ore_block", "filler_block"].map(|k| state_name(&rule[k]))),
        // 原版 MaterialSystem.generateBands 里写死的七种
        Some("minecraft:bandlands") => out.extend(["", "orange_", "yellow_", "brown_", "red_", "white_", "light_gray_"].map(|c| format!("minecraft:{c}terracotta"))),
        other => panic!("不认识的地表规则 {other:?}"),
    }
}

/// vanilla-terrain / 方块对照表 / 都对得上
#[test]
fn every_block_is_known() {
    let settings = jar_json("data/minecraft/worldgen/noise_settings/overworld.json");
    let mut blocks: BTreeSet<String> = ["default_block", "default_fluid"].map(|k| state_name(&settings[k])).into();
    rule_blocks(&settings["material_rule"], &mut BTreeSet::new(), &mut blocks);
    // 确认真的走到了底：基岩、地下、地表、恶地、矿脉各看一个
    for name in ["bedrock", "deepslate", "water", "grass_block", "powder_snow", "light_gray_terracotta", "raw_iron_block"] {
        assert!(blocks.contains(&format!("minecraft:{name}")), "没收集到 {name}：{blocks:?}");
    }

    let log = Capture::start();
    let got: BTreeMap<&str, String> = blocks.iter().map(|n| (n.as_str(), name_of(block_for(n)))).collect();
    let wrong: Vec<_> = got.iter().filter(|(name, to)| to.as_str() != expected_name(name)).collect();
    assert!(wrong.is_empty(), "没对到同名的方块：{wrong:?}");
    assert_eq!(block_for("minecraft:deepslate"), STONE, "深板岩要对到石头");
    let warned: Vec<&String> = blocks.iter().filter(|n| log.has(n)).collect();
    assert!(warned.is_empty(), "这些方块写了警告：{warned:?}");
}

/// vanilla-terrain / 方块对照表 / 不认识的方块
#[test]
fn unknown_block_becomes_stone() {
    let log = Capture::start();
    assert_eq!(block_for("nobody:rock"), STONE, "要当作石头");
    assert!(log.has("nobody:rock"), "没有含 nobody:rock 的警告：{:?}", log.lines());
}

// ---------------- 群系能查到 ----------------

/// vanilla-terrain / 群系能查到 / 查群系
#[test]
fn biome_lookup() {
    let mut random = 0x9E37_79B9_7F4A_7C15u64;
    let mut below = |n: i32| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random >> 33) as i32 % n
    };
    let mut seen = BTreeSet::new();
    for _ in 0..1000 {
        let (x, y, z) = (below(40_000) - 20_000, MIN_Y + below(384), below(40_000) - 20_000);
        let want = DIRECT.biome(x, y, z);
        assert_eq!(TERRAIN.biome(x, y, z), Some(want), "({x}, {y}, {z})");
        seen.insert(want.name());
    }
    assert!(seen.len() >= 15, "散布的位置只碰到 {} 种群系：{seen:?}", seen.len());
}

// ---------------- 群系的颜色 ----------------

/// 官方 jar 的草、树叶颜色图，0xRRGGBB。
static MAPS: LazyLock<[Vec<u32>; 2]> = LazyLock::new(|| {
    ["grass", "foliage"].map(|n| {
        let name = format!("assets/minecraft/textures/colormap/{n}.png");
        let image = assets::decode_png(&jar_file(&name)).unwrap_or_else(|e| panic!("{name}：{e}"));
        assert_eq!((image.width, image.height), (256, 256), "{name} 的大小");
        image.pixels.chunks_exact(4).map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect()
    })
});

fn maps() -> ColorMaps<'static> {
    ColorMaps { grass: &MAPS[0], foliage: &MAPS[1] }
}

fn biome_data(name: &str) -> &'static world::biome::Biome {
    TERRAIN.biome_data().expect("原版世界要有群系数据").get(BiomeKey::of(name)).unwrap_or_else(|| panic!("没有群系 {name}"))
}

/// vanilla-terrain / 群系的颜色 / 几个群系
#[test]
fn biome_colors() {
    let grass = |name: &str| format!("#{:06x}", biome_data(name).grass_color(100.0, -200.0, &maps()));
    let foliage = |name: &str| format!("#{:06x}", biome_data(name).foliage_color(&maps()));
    assert_eq!(grass("minecraft:plains"), "#91bd59", "平原的草");
    assert_eq!(foliage("minecraft:plains"), "#77ab2f", "平原的树叶");
    assert_eq!(grass("minecraft:desert"), "#bfb755", "沙漠的草");
    assert_eq!(grass("minecraft:badlands"), "#90814d", "恶地的草");
    assert_eq!(foliage("minecraft:badlands"), "#9e814d", "恶地的树叶");
    assert_eq!(format!("#{:06x}", biome_data("minecraft:warm_ocean").water), "#43d5ee", "暖海的水");
}

/// 水下的雾（`WaterFogEnvironment` 读的三个属性）：数值在 `OverworldBiomes.java` 里，没写的群系是默认的。
#[test]
fn water_fog() {
    use world::biome::WaterFog;
    let own = [("swamp", 0x232317, 0.85), ("mangrove_swamp", 0x4d7a60, 0.85), ("warm_ocean", 0x041f33, 1.0), ("lukewarm_ocean", 0x041633, 1.0), ("deep_lukewarm_ocean", 0x041633, 1.0), ("cherry_grove", 0x5db7ef, 1.0), ("pale_garden", 0x556980, 1.0), ("dappled_forest", 0x375154, 1.0), ("sulfur_caves", 0x17543c, 1.0)];
    for (name, color, far) in own {
        let color = [16, 8, 0].map(|s| (color >> s & 255) as f32 / 255.0);
        assert_eq!(biome_data(&format!("minecraft:{name}")).water_fog, WaterFog { color, start: -8.0, end: 96.0 * far }, "{name}");
    }
    let data = TERRAIN.biome_data().expect("原版世界要有群系数据");
    let other: Vec<_> = data.keys().filter(|k| data.get(*k).unwrap().water_fog != WaterFog::DEFAULT).map(|k| k.name()).collect();
    assert_eq!(other.len(), own.len(), "只有这些群系有自己的水下雾：{other:?}");
}

/// 四分之一格的群系不经过随机偏移，和直接用 `levelgen` 算的一样。
#[test]
fn quart_biomes() {
    for i in 0..400 {
        let q = [i * 37 - 7000, i % 90 - 16, 5000 - i * 23];
        assert_eq!(TERRAIN.noise_biome(q[0], q[1], q[2]), Some(DIRECT.chunk_biomes(q[0] >> 2, q[2] >> 2).get(q[0], q[1], q[2])), "{q:?}");
    }
}

/// vanilla-terrain / 群系的颜色 / 沼泽的草
#[test]
fn swamp_grass() {
    // 每个沼泽格点周围取 4×4 个，散在好几片沼泽里
    let swamp = BiomeKey::of("minecraft:swamp");
    let places: Vec<(i32, i32)> = GRID
        .iter()
        .filter(|p| p.biome == swamp)
        .flat_map(|p| (0..16).map(move |i| (p.x + i % 4 * 5, p.z + i / 4 * 5)))
        .filter(|&(x, z)| TERRAIN.biome(x, SEA + 1, z) == Some(swamp))
        .take(1000)
        .collect();
    assert_eq!(places.len(), 1000, "原点附近的沼泽不够取 1000 个位置");

    let biome = biome_data("minecraft:swamp");
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for (x, z) in places {
        *count.entry(format!("#{:06x}", biome.grass_color(x as f64, z as f64, &maps()))).or_default() += 1;
    }
    let colors: Vec<&str> = count.keys().map(String::as_str).collect();
    assert_eq!(colors, ["#4c763c", "#6a7039"], "只能有这两种，两种都要有：{count:?}");
}

// ---------------- 群系的天气和生物 ----------------

/// 下雨的时候这个高度落下来的是什么。
fn falling(c: &Climate, y: i32) -> &'static str {
    match (c.rain, c.cold(y)) {
        (false, _) => "什么也不下",
        (true, true) => "雪",
        (true, false) => "雨",
    }
}

/// vanilla-terrain / 群系的天气和生物 / 雨雪
#[test]
fn rain_or_snow() {
    for (biome, want) in [("minecraft:snowy_plains", "雪"), ("minecraft:plains", "雨"), ("minecraft:desert", "什么也不下")] {
        let (cx, cz) = pure_chunk(biome);
        assert_eq!(DIRECT.biome(cx * 16 + 8, 70, cz * 16 + 8).name(), biome, "区块 ({cx}, {cz}) 要是 {biome}");
        assert_eq!(falling(&TERRAIN.climate(cx, cz), 70), want, "{biome} 区块 ({cx}, {cz})");
    }
}

/// vanilla-terrain / 群系的天气和生物 / 高处下雪
#[test]
fn snow_up_high() {
    let biome = "minecraft:windswept_hills";
    let (cx, cz) = pure_chunk(biome);
    for y in [70, 200] {
        assert_eq!(DIRECT.biome(cx * 16 + 8, y, cz * 16 + 8).name(), biome, "区块 ({cx}, {cz}) 的 y = {y} 要是 {biome}");
    }
    assert_eq!(biome_data(biome).temperature, 0.2, "风袭丘陵的温度");
    let c = TERRAIN.climate(cx, cz);
    assert_eq!(falling(&c, 70), "雨", "区块 ({cx}, {cz}) 的 y = 70");
    assert_eq!(falling(&c, 200), "雪", "区块 ({cx}, {cz}) 的 y = 200");
}

// ---------------- 远景 ----------------

/// 256×256 格里每 4 格一点，真正生成的列和远景的地面。
struct Compared {
    /// 真正生成的列：最高的实心方块，和它上面的水面（没有 = None）。
    real: Vec<(i32, Option<i32>)>,
    far: Vec<(i32, Option<i32>)>,
}

fn compare_far(s: &Site) -> Compared {
    let (x0, z0) = (s.cx * 16 - 128, s.cz * 16 - 128);
    let list: Vec<(i32, i32)> = (0..256).map(|i| (s.cx - 8 + i % 16, s.cz - 8 + i / 16)).collect();
    let cols = columns(&list);
    let far = TERRAIN.grounds(x0, z0, 4, 64).expect("原版地形不用等数据");
    assert_eq!(far.len(), 64 * 64);
    // 远景的一格取的是格子中间那一点
    let real = (0..64 * 64).map(|i| {
        let (x, z) = (x0 + i % 64 * 4 + 2, z0 + i / 64 * 4 + 2);
        let c = &cols[&(x >> 4, z >> 4)];
        let at = |y: i32| c.get((x & 15) as usize, y, (z & 15) as usize);
        let first = (MIN_Y..=MAX_Y).rev().find(|&y| at(y) != AIR).expect("一整列都是空气");
        let top = (MIN_Y..=first).rev().find(|&y| !fluid(at(y))).expect("一整列都没有实心方块");
        (top, (first > top).then_some(first))
    });
    Compared { real: real.collect(), far: far.iter().map(|g| (g.top, (g.water > g.top).then_some(g.water))).collect() }
}

/// vanilla-terrain / 远景 / 高度接得上
#[test]
fn far_height_matches() {
    let c = compare_far(site("山地"));
    let (low, high) = (c.real.iter().map(|r| r.0).min().unwrap(), c.real.iter().map(|r| r.0).max().unwrap());
    assert!(high - low >= 40, "这一片不像山地：从 {low} 到 {high}");
    let off: i32 = c.real.iter().zip(&c.far).map(|(r, f)| (r.0 - f.0).abs()).sum();
    let mean = off as f64 / c.real.len() as f64;
    assert!(mean <= 2.0, "山地的高度差平均 {mean:.2} 格，超过 2 格");

    // 山地那一片不一定有海，海面高度在海边比
    let c = compare_far(site("海边"));
    let both: Vec<(i32, i32)> = c.real.iter().zip(&c.far).filter_map(|(r, f)| Some((r.1?, f.1?))).collect();
    assert!(both.len() >= 200, "海边两边都有水的只有 {} 点", both.len());
    for (real, far) in both {
        assert_eq!((real, far), (SEA, SEA), "海面高度（真正生成的，远景的）");
    }
}

/// vanilla-terrain / 远景 / 有画面
#[test]
fn far_tiles_have_meshes() {
    let level = LEVELS as u32 - 1;
    // 最粗一级一块 1024×1024 格，里面 16×16 个格点；数每块里有几个是海
    let mut oceans: BTreeMap<(i32, i32), Vec<&Point>> = BTreeMap::new();
    let tile = |p: &Point| (p.x.div_euclid(1024), p.z.div_euclid(1024));
    for p in GRID.iter() {
        let list = oceans.entry(tile(p)).or_default();
        if p.ocean() {
            list.push(p);
        }
    }
    // 一块半海半地的，一块海最多的
    let half = oceans.iter().find(|(_, l)| (64..=192).contains(&l.len())).expect("找不到半海半地的一块");
    let sea = oceans.iter().max_by_key(|(_, l)| l.len()).unwrap();
    assert!(sea.1.len() > 192, "找不到大片是海的一块，最多的 {:?} 只有 {} / 256", sea.0, sea.1.len());

    // 先看真正的地形：两块里确实有海水，半海半地的那块确实有露出水面的地
    let column = |p: &Point| (DIRECT.generate(p.x >> 4, p.z >> 4), (p.x & 15) as usize, (p.z & 15) as usize);
    for (at, list) in [half, sea] {
        let found = list.iter().take(16).any(|p| {
            let (c, x, z) = column(p);
            c.get(x, SEA, z) == BlockState::WATER
        });
        assert!(found, "{at:?} 这一块里没找到海水");
    }
    let found = GRID.iter().filter(|p| tile(p) == *half.0 && !p.ocean()).take(16).any(|p| {
        let (c, x, z) = column(p);
        tops(&c)[z * 16 + x] > SEA
    });
    assert!(found, "{:?} 这一块里没找到地", half.0);

    let water = world::visual::visuals().far_water as u32;
    for (what, &(tx, tz), land) in [("半海半地", half.0, true), ("大片海", sea.0, false)] {
        let (meshes, _) = mesh_tile(&TERRAIN, level, tx, tz, &TopOverrides::new()).expect("原版地形不用等数据");
        assert!(!meshes.is_empty(), "{what} ({tx}, {tz})：没有网格");
        // 朝上的面：材质编号在高 32 位，y 是第 4 到 7 位
        let (mut wet, mut ground) = (0, 0);
        for m in &meshes {
            assert_eq!(m.level, level, "网格的级");
            for f in &m.mesh.faces {
                let w0 = *f as u32;
                if w0 & MODEL_BIT != 0 || w0 >> 20 & 7 != 2 {
                    continue;
                }
                if (f >> 32) as u32 != water {
                    ground += 1;
                    continue;
                }
                wet += 1;
                let low = m.origin[1] + ((w0 >> 4 & 15) << m.v_log2) as i32;
                assert!((low..low + (1 << m.v_log2)).contains(&SEA), "{what} ({tx}, {tz})：水面在 y = {low} 那一格，海面应该在 {SEA}");
            }
        }
        assert!(wet > 0, "{what} ({tx}, {tz})：有海，网格里没有水");
        assert!(ground > 0 || !land, "{what} ({tx}, {tz})：网格里没有地面");
    }
}
