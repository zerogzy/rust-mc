//! 场景测试：原版主世界的列带着群系上线路（能力 chunk-wire，需求「一列带着群系」）。
//!
//! 对照的群系是测试自己用 `levelgen` 逐格算的（[`DIRECT`]），不经过 `world::vanilla`。
//! 要本机的官方 26.3 jar，没有就失败。不读 jar 的场景在 `scenario_chunk_wire.rs`。

use levelgen::{BiomeKey, MultiNoiseBiomeSource, WorldgenData};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use world::Column;
use world::generator::{GeneratorContext, Registry};
use world::terrain_gen::Terrain;
use world::wire::{Incoming, Names, Outgoing, decode, encode};

const SEED: i64 = 12345;
/// 隔得远一些，群系才不一样；正负都有。
const COLUMNS: [(i32, i32); 6] = [(0, 0), (-7, 12), (150, -90), (-260, -310), (400, 380), (-500, 220)];

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

/// 对照：直接用 `levelgen`，底层取法。
static DIRECT: LazyLock<levelgen::ChunkGenerator> = LazyLock::new(|| {
    let data = WorldgenData::open(&JAR).unwrap();
    let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
    levelgen::ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), SEED).unwrap()
});

/// 游戏按预设 `minecraft:normal` 建的地形。
static TERRAIN: LazyLock<Terrain> = LazyLock::new(terrain);

fn terrain() -> Terrain {
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal").clone();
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

fn column((cx, cz): (i32, i32)) -> Arc<Column> {
    TERRAIN.column(cx, cz, 0).expect("原版地形不用等数据")
}

/// 一列里每个 4×4×4 格的世界坐标（四分之一格）。
fn quarts((cx, cz): (i32, i32)) -> impl Iterator<Item = [i32; 3]> {
    let h = TERRAIN.height();
    (h.min_y() >> 2..h.end() >> 2).flat_map(move |y| (0..16).map(move |i| [cx * 4 + (i & 3), y, cz * 4 + (i >> 2)]))
}

fn biome(col: &Column, [x, y, z]: [i32; 3]) -> BiomeKey {
    col.biomes.as_ref().expect("原版主世界的列要带群系").get(x, y, z)
}

/// 能力 chunk-wire / 需求「一列带着群系」/ 场景「和生成器算的一样」
#[test]
fn column_biomes_match_the_noise_generator() {
    let mut kinds = BTreeSet::new();
    for at in COLUMNS {
        let col = column(at);
        for q in quarts(at) {
            let want = DIRECT.noise_biome(q[0], q[1], q[2]);
            assert_eq!(biome(&col, q).name(), want.name(), "列 {at:?} 的四分之一格 {q:?}");
            kinds.insert(want.name());
        }
    }
    assert!(kinds.len() > 2, "前提：这几列有好几种群系，只有 {kinds:?}");
}

/// 能力 chunk-wire / 需求「一列带着群系」/ 场景「命令改过的群系」
#[test]
fn edited_biomes_go_over_the_wire() {
    const DESERT: &str = "minecraft:desert";
    // 自己建一份：别的测试共用的那份不能改
    let t = terrain();
    let at = (0, 0);
    let col = t.column(at.0, at.1, 0).expect("原版地形不用等数据");
    let before = t.climate(at.0, at.1);
    assert!(quarts(at).all(|q| biome(&col, q).name() != DESERT), "前提：这一列原来没有沙漠");
    // 整个高度，x 到 11 为止：第 12 到 15 格不改
    let (lo, hi) = ([0, t.height().min_y(), 0], [11, t.height().max_y(), 15]);
    assert!(t.generator().fill_biomes(lo, hi, DESERT, &|_| true) > 0);

    let names = Names::local(t.biome_data().map(|b| &**b));
    let bytes = encode(&t, at, &col, &Outgoing::new(&names));
    let (got, climate) = decode(&bytes, at, t.height(), &Incoming::new(&names).unwrap()).unwrap();
    for q in quarts(at) {
        let want = if q[0] < 3 { DESERT } else { biome(&col, q).name() };
        assert_eq!(biome(&got, q).name(), want, "四分之一格 {q:?}");
    }
    assert_eq!(climate, t.climate(at.0, at.1));
    assert_ne!(climate, before, "前提：改过以后气候变了");
}

/// 能力 chunk-wire / 需求「一列带着群系」/ 场景「没有生成器也能查」
#[test]
fn decoded_column_keeps_biomes_and_climate() {
    let names = Names::local(TERRAIN.biome_data().map(|b| &**b));
    let out = Outgoing::new(&names);
    // 客户端只有服务器发来的名字表，没有生成器
    let inc = Incoming::new(&Names::decode(&names.encode()).unwrap()).unwrap();
    let mut climates = BTreeSet::new();
    for at in COLUMNS {
        let col = column(at);
        let (got, climate) = decode(&encode(&TERRAIN, at, &col, &out), at, TERRAIN.height(), &inc).unwrap_or_else(|e| panic!("列 {at:?}：{e}"));
        for q in quarts(at) {
            assert_eq!(biome(&got, q).name(), biome(&col, q).name(), "列 {at:?} 的四分之一格 {q:?}");
        }
        let want = TERRAIN.climate(at.0, at.1);
        assert_eq!((climate.temp, climate.rain, climate.lapse, climate.from), (want.temp, want.rain, want.lapse, want.from), "列 {at:?} 的气候");
        climates.insert((want.temp.to_bits(), want.rain, want.from));
        // 方块也要一样（没有模组，没有埋着的矿）
        for y in TERRAIN.height().ys() {
            for i in 0..256 {
                assert_eq!(got.get(i & 15, y, i >> 4), col.get(i & 15, y, i >> 4), "列 {at:?} 的 ({}, {y}, {})", i & 15, i >> 4);
            }
        }
    }
    assert!(climates.len() > 1, "前提：这几列的气候不全一样");
}
