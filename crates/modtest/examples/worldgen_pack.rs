//! 拼截图用的 `rmc_test_g` jar（openspec 变更 mod-worldgen，design.md D8）：
//! `cargo run -p modtest --example worldgen_pack -- <空目录>`，然后带 `testmods` 特性编的 client 用环境变量 `RMC_TEST_JARS`
//! 指这个目录，跑 `--ui-test worldgen:<ore|pillar>`。
//!
//! 矿：每个区块 20 条、size 12，地面往下的整段都有；柱子：每个区块约半根，4 格高、横伸 2 格。

use modtest::testgen::Pack;
use serde_json::json;

/// 16×16 的贴图：`bg` 底上按 `f` 画 `fg`。
fn texture(bg: [u8; 3], fg: [u8; 3], f: impl Fn(u32, u32) -> bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 16, 16);
    e.set_color(png::ColorType::Rgb);
    let data: Vec<u8> = (0..256).flat_map(|i| if f(i % 16, i / 16) { fg } else { bg }).collect();
    e.write_header().and_then(|mut w| w.write_image_data(&data)).expect("写 png");
    out
}

fn main() {
    let dir = std::env::args().nth(1).expect("用法：worldgen_pack <目录>");
    let ore = json!({
        "type": "minecraft:ore", "size": 12, "discard_chance_on_air_exposure": 0.0,
        "targets": [{ "target": { "predicate_type": "minecraft:tag_match", "tag": "minecraft:stone_ore_replaceables" }, "state": "rmc_test_g:ore" }]
    });
    let deep = json!({ "type": "minecraft:uniform", "min_inclusive": { "above_bottom": 0 }, "max_inclusive": { "absolute": 60 } });
    let mut pack = Pack::new()
        .feature("ore", ore)
        .placed("ore", json!("rmc_test_g:ore"), json!([{ "type": "minecraft:count", "count": 20 }, { "type": "minecraft:in_square" }, { "type": "minecraft:height_range", "height": deep }, { "type": "minecraft:biome" }]))
        .feature("pillar", json!({ "type": "rmc_test_g:pillar", "height": 4, "arm": 2 }))
        .placed("pillar", json!("rmc_test_g:pillar"), json!([{ "type": "minecraft:rarity_filter", "chance": 2 }, { "type": "minecraft:in_square" }, { "type": "minecraft:biome" }]))
        .add_features("ore", "#minecraft:is_overworld", "rmc_test_g:ore", "underground_ores")
        .add_features("pillar", "#minecraft:is_overworld", "rmc_test_g:pillar", "vegetal_decoration");
    // 矿：洋红底上的黄块；柱子：青底白格
    let looks = [
        ("ore", texture([200, 30, 200], [250, 220, 40], |x, y| (x / 3 + y / 3) % 3 == 0)),
        ("pillar", texture([30, 170, 180], [245, 245, 245], |x, y| x % 8 == 0 || y % 8 == 0)),
        ("marker", texture([240, 120, 20], [40, 40, 40], |x, y| x == y)),
    ];
    for (n, png) in looks {
        let text = |v: serde_json::Value| serde_json::to_vec(&v).unwrap();
        pack = pack
            .file(&format!("assets/rmc_test_g/textures/block/{n}.png"), png)
            .file(&format!("assets/rmc_test_g/blockstates/{n}.json"), text(json!({ "variants": { "": { "model": format!("rmc_test_g:block/{n}") } } })))
            .file(&format!("assets/rmc_test_g/models/block/{n}.json"), text(json!({ "parent": "minecraft:block/cube_all", "textures": { "all": format!("rmc_test_g:block/{n}") } })))
            .file(&format!("assets/rmc_test_g/items/{n}.json"), text(json!({ "model": { "type": "minecraft:model", "model": format!("rmc_test_g:block/{n}") } })));
    }
    let to = std::path::Path::new(&dir).join("rmc-test-g.jar");
    std::fs::copy(pack.write(), &to).unwrap_or_else(|e| panic!("写 {}：{e}", to.display()));
    println!("写好 rmc-test-g.jar");
}
