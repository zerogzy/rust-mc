//! 按气候带放的模组地物（`worldgen::bands`），在真实地球模组的平地替身上生成。

use real_earth::stub::{self, Stub};
use serde_json::json;
use world::climate::Band;
use world::generated::Generated;
use world::worldgen::{Builder, JsonFile};

/// 带随机数的规则（`random_block_match`、露空丢弃）也和一次放出多少区段无关：每格的随机数按坐标算，不按顺序取。
#[test]
fn random_rules_do_not_depend_on_order() {
    let file = |id: &str, json| JsonFile { id: id.into(), at: id.into(), json };
    let ore = json!({
        "type": "minecraft:ore", "size": 20, "discard_chance_on_air_exposure": 0.5,
        "targets": [{"target": {"predicate_type": "minecraft:random_block_match", "block": "minecraft:stone", "probability": 0.5}, "state": "minecraft:gold_block"}]
    });
    let placed = json!({"feature": "t:ore", "placement": [
        {"type": "minecraft:count", "count": 12}, {"type": "minecraft:in_square"},
        {"type": "minecraft:height_range", "height": {"type": "minecraft:uniform", "min_inclusive": {"above_bottom": 0}, "max_inclusive": {"absolute": 63}}}
    ]});
    let mut b = Builder::new(world::reg(), &[], &[file("t:ore", ore)], &[file("t:ore", placed)]);
    for band in Band::ALL {
        b.add(band, 6, "t:ore");
    }
    let t = stub::terrain(Stub::flat(200, world::STONE, "Cfb"), b.finish(), &Generated::default());
    let gold = world::reg().default_of("gold_block").unwrap();
    for c in 0..8 {
        let all = t.column(c, 3, u128::MAX).unwrap();
        let mut steps = (*t.column(c, 3, 0).unwrap()).clone();
        for sy in [5, 0, 11, 3, 1, 12, 2, 4, 10, 6, 9, 7, 8] {
            t.unearth(&mut steps, c, 3, 1 << sy);
        }
        let mut n = 0;
        for y in 0..220 {
            for i in 0..256 {
                let (x, z) = (i & 15, i >> 4);
                assert_eq!(steps.get(x, y, z), all.get(x, y, z), "列 {c} ({x}, {y}, {z})");
                n += (all.get(x, y, z) == gold) as u32;
            }
        }
        assert!(n > 100, "前提：放进了矿，只有 {n} 个");
    }
}
