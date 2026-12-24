//! 模组的地物让生成慢多少（openspec 变更 mod-worldgen，design.md D8）：地面 y = 200 的平地上生成 2000 列，
//! 分没有地物、10 种矿、10 种矿加一种自定义地物三种，各跑 5 轮取中位数，打印每列多少微秒。单线程。
//! 用法：`cargo run --release -p world --bin bench_worldgen`；后面加 `-- <官方 jar 的路径>` 是量原版主世界的地形。

use serde_json::{Value, json};
use std::time::Instant;
use world::climate::Band;
use world::generated::Generated;
use world::terrain_gen::{Stub, Terrain};
use world::worldgen::{Builder, Feature, FeatureLookup, JsonFile, RandomSource, WorldGenLevel};

/// 在地面上立一根 4 格高的石柱。
struct Post;

impl Feature for Post {
    fn place(&self, level: &mut WorldGenLevel, _: &mut RandomSource, o: glam::IVec3) -> bool {
        let y = level.height(o.x, o.z);
        (0..4).all(|k| level.set_block(glam::IVec3::new(o.x, y + k, o.z), world::STONE))
    }
}

fn post(_: &Value, _: &FeatureLookup) -> Result<Box<dyn Feature>, String> {
    Ok(Box::new(Post))
}

fn table(ores: usize, custom: bool) -> Option<std::sync::Arc<world::worldgen::Table>> {
    let file = |id: String, json| JsonFile { at: id.clone(), id, json };
    let square = json!({"type": "minecraft:in_square"});
    let mut placed = Vec::new();
    for i in 0..ores {
        let ore = json!({"type": "minecraft:ore", "size": 9, "discard_chance_on_air_exposure": 0.0, "targets": [
            {"target": {"predicate_type": "minecraft:tag_match", "tag": "minecraft:stone_ore_replaceables"}, "state": "minecraft:gold_block"}]});
        let height = json!({"type": "minecraft:height_range", "height": {"type": "minecraft:trapezoid", "min_inclusive": {"absolute": -24}, "max_inclusive": {"absolute": 63}}});
        placed.push(file(format!("bench:ore{i}"), json!({"feature": ore, "placement": [{"type": "minecraft:count", "count": 10}, square, height]})));
    }
    if custom {
        placed.push(file("bench:post".into(), json!({"feature": {"type": "bench:post"}, "placement": [{"type": "minecraft:count", "count": 2}, square]})));
    }
    let types: [(world::Identifier, world::worldgen::FeatureCodec); 1] = [(world::Identifier::parse("bench:post").unwrap(), post)];
    let mut b = Builder::new(world::reg(), &types, &[], &placed);
    for band in Band::ALL {
        for p in &placed {
            b.add(band, 6, &p.id);
        }
    }
    b.finish()
}

/// 原版主世界：建一次生成器、一列、远景的一块各要多久（openspec 变更 vanilla-terrain，任务 6.2）。
fn vanilla(jar: &std::path::Path) {
    use world::generator::{GeneratorContext, Registry};
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").unwrap();
    let new = || {
        let c = GeneratorContext {
            seed: 12345,
            settings: &p.overworld.settings,
            dimension: &p.overworld.dimension,
            jar: Some(jar),
            bare: &[],
            generated: &Generated::default(),
            table: None,
            biome_tags: &r.biome_tags,
        };
        r.create(p.id, p.overworld.clone(), &c).expect("建不了原版世界")
    };
    let ms = |f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        t.elapsed().as_secs_f64() * 1e3
    };
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        (v[v.len() / 2], v[0], v[v.len() - 1])
    };
    println!("第一次建生成器（含读 jar） {:.0} ms，再建一次 {:.0} ms", ms(&mut || drop(new())), ms(&mut || drop(new())));
    let (m, a, b) = median((0..5).map(|k| {
        let w = new();
        // 每轮换一处，连着的 16×16 列
        ms(&mut || (0..256).for_each(|i| drop(std::hint::black_box(w.column(k * 500 + i % 16, i / 16, 0))))) / 256.0
    }).collect());
    println!("每列 {m:.2} ms（最小 {a:.2}，最大 {b:.2}；五处地方，差别含地形不同）");
    let w = new();
    for step in [4, 8, 16, 32, 64] {
        let (m, a, b) = median((0..5).map(|k| ms(&mut || drop(std::hint::black_box(w.grounds(k * 5000, 0, step, 34))))).collect());
        println!("远景一块 34×34 点、每点 {step} 格：{m:.1} ms（最小 {a:.1}，最大 {b:.1}）");
    }
}

fn main() {
    if let Some(jar) = std::env::args_os().nth(1) {
        return vanilla(jar.as_ref());
    }
    const N: i32 = 2000;
    for (name, ores, custom) in [("没有地物", 0, false), ("10 种矿", 10, false), ("10 种矿加自定义地物", 10, true)] {
        let mut t: Vec<f64> = (0..5)
            .map(|_| {
                let w = Terrain::stub(Stub::flat(200, world::STONE, "Cfb"), table(ores, custom), &Generated::default());
                w.column(-9, -9, 0);
                let start = Instant::now();
                for i in 0..N {
                    std::hint::black_box(w.column(i % 50, i / 50, 0));
                }
                start.elapsed().as_secs_f64() * 1e6 / N as f64
            })
            .collect();
        t.sort_by(f64::total_cmp);
        println!("{name}：每列 {:.1} 微秒（最小 {:.1}，最大 {:.1}）", t[2], t[0], t[4]);
    }
}
