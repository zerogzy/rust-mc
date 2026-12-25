//! 模组的地物让生成慢多少（openspec 变更 mod-worldgen，design.md D8）：地面 y = 200 的平地替身上生成 2000 列，
//! 分没有地物、10 种矿、10 种矿加一种自定义地物三种，各跑 5 轮取中位数，打印每列多少微秒。单线程。
//! 用法：`cargo run --release -p real_earth --example bench_features`。
//!
//! 原来在 `crates/world/src/bin/bench_worldgen.rs` 里，真实地球搬成模组后跟着平地替身搬到这里（earth-mod design.md D10）。

use modapi::serde_json::{Value, json};
use real_earth::stub::{self, Stub};
use std::time::Instant;
use world::climate::Band;
use world::generated::Generated;
use world::worldgen::{Builder, Feature, FeatureLookup, JsonFile, RandomSource, WorldGenLevel};

/// 在地面上立一根 4 格高的石柱。
struct Post;

impl Feature for Post {
    fn place(&self, level: &mut WorldGenLevel, _: &mut RandomSource, o: modapi::IVec3) -> bool {
        let y = level.height(o.x, o.z);
        (0..4).all(|k| level.set_block(modapi::IVec3::new(o.x, y + k, o.z), world::STONE))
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

fn main() {
    const N: i32 = 2000;
    for (name, ores, custom) in [("没有地物", 0, false), ("10 种矿", 10, false), ("10 种矿加自定义地物", 10, true)] {
        let mut t: Vec<f64> = (0..5)
            .map(|_| {
                let w = stub::terrain(Stub::flat(200, world::STONE, "Cfb"), table(ores, custom), &Generated::default());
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
