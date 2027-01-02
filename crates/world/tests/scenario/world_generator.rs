//! 场景测试：生成器和世界预设的登记（openspec 变更 vanilla-terrain，specs/world-generator/spec.md 的「注册生成器和世界预设」
//! 「超平坦照原版」「厚平地和真实地球不变」，一个场景一个测试；后两条是变更 flat-vanilla 写的）。
//!
//! 这里直接用 [`Registry`]，不经过模组的登记入口。「真实地球的代码」在 mods/real_earth/tests/integration/terrain_unchanged.rs。

use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use world::generator::{ChunkGenerator, DimensionType, GeneratorContext, LevelStem, Registry, WorldPreset};
use world::terrain_gen::{Ground, Terrain};
use world::{AIR, Column, Identifier, LevelHeight, STONE, name_of};

// ---------------- 辅助 ----------------

fn id(name: &str) -> Identifier {
    Identifier::parse(name).expect("测试里的名字要合法")
}

/// 测试模组的生成器：y = 5 整层石头，别处空气。
struct Slab {
    height: LevelHeight,
}

const SLAB_Y: i32 = 5;

impl ChunkGenerator for Slab {
    fn column(&self, _cx: i32, _cz: i32, _open: u128) -> Option<Arc<Column>> {
        let mut c = Column::with_height(self.height);
        for i in 0..256 {
            c.set(i % 16, SLAB_Y, i / 16, STONE);
        }
        Some(Arc::new(c))
    }

    fn grounds(&self, _x0: i32, _z0: i32, _step: i32, n: usize) -> Option<Vec<Ground>> {
        Some(vec![Ground { top: SLAB_Y, id: STONE, fill: STONE, water: self.height.min_y() - 1, cover: 0, sea: false }; n * n])
    }
}

fn slab(c: &GeneratorContext, _: &Registry) -> Result<Box<dyn ChunkGenerator>, String> {
    Ok(Box::new(Slab { height: c.dimension.height }))
}

/// 用生成器 `generator` 的预设，维度类型最低 −16、高 64。
fn preset(name: &str, generator: &str) -> WorldPreset {
    let dimension = DimensionType::new(id("rmc_test_gen:low"), -16, 64).expect("−16、64 是对的高度");
    WorldPreset { id: id(name), name: "测试".into(), overworld: LevelStem { dimension, generator: id(generator), settings: json!({}) }, dimensions: Vec::new() }
}

/// 按登记的预设建地形。
pub(super) fn create(r: &Registry, name: &str, jar: Option<&Path>) -> Terrain {
    let p = r.preset(name).unwrap_or_else(|| panic!("没有预设 {name}"));
    let generated = Default::default();
    let ctx = GeneratorContext {
        seed: 12345,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar,
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("按 {name} 建不了地形：{e}"))
}

// ---------------- 注册生成器和世界预设 ----------------

/// world-generator / 注册生成器和世界预设 / 自带的预设
#[test]
fn builtin_presets() {
    let r = Registry::builtin();
    let ids: Vec<&str> = r.presets().iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["minecraft:normal", "minecraft:flat"], "自带的预设和次序（第一个是默认的）");
    assert_eq!(r.check(), Vec::<String>::new(), "自带的预设用的生成器都要登记过");
}

/// world-generator / 注册生成器和世界预设 / 模组加一个预设
#[test]
fn mod_adds_a_preset() {
    let mut r = Registry::builtin();
    r.add_generator(id("rmc_test_gen:slab"), slab).expect("登记生成器");
    r.add_preset(preset("rmc_test_gen:slab_world", "rmc_test_gen:slab")).expect("登记预设");
    assert_eq!(r.check(), Vec::<String>::new(), "生成器登记过，不该报错");

    let t = create(&r, "rmc_test_gen:slab_world", None);
    assert_eq!(t.preset().as_str(), "rmc_test_gen:slab_world", "地形记的预设");
    assert_eq!((t.height().min_y(), t.height().max_y()), (-16, 47), "世界最低、最高的一格");

    let c = t.column(0, 0, 0).expect("不用等数据");
    assert_eq!((c.height.min_y(), c.height.max_y()), (-16, 47), "列的最低、最高的一格");
    for y in -16..=47 {
        let want = if y == 5 { STONE } else { AIR };
        for i in 0..256 {
            assert_eq!(c.get(i % 16, y, i / 16), want, "({}, {y}, {})", i % 16, i / 16);
        }
    }
}

/// world-generator / 注册生成器和世界预设 / 登记两次
#[test]
fn registering_twice_is_an_error() {
    let mut r = Registry::builtin();
    r.add_generator(id("rmc_test_gen:slab"), slab).expect("第一次登记");
    let e = r.add_generator(id("rmc_test_gen:slab"), slab).expect_err("第二次登记生成器要报错");
    assert!(e.contains("rmc_test_gen:slab"), "报错里没有生成器的 id：{e}");

    // 需求正文：预设也一样
    r.add_preset(preset("rmc_test_gen:slab_world", "rmc_test_gen:slab")).expect("第一次登记预设");
    let e = r.add_preset(preset("rmc_test_gen:slab_world", "rmc_test_gen:slab")).expect_err("第二次登记预设要报错");
    assert!(e.contains("rmc_test_gen:slab_world"), "报错里没有预设的 id：{e}");
}

/// world-generator / 注册生成器和世界预设 / 没登记的生成器
#[test]
fn preset_with_unknown_generator_is_an_error() {
    let mut r = Registry::builtin();
    r.add_preset(preset("rmc_test_gen:lost_world", "nobody:gen")).expect("登记预设时生成器可以还没登记");
    let errors = r.check();
    assert_eq!(errors.len(), 1, "只有这一个预设不对：{errors:?}");
    for name in ["nobody:gen", "rmc_test_gen:lost_world"] {
        assert!(errors[0].contains(name), "报错里没有 {name}：{}", errors[0]);
    }
}

// ---------------- 超平坦、厚平地 ----------------

/// 逐层核对两个区块，每一层只能有一种方块。
fn check_layers(t: &Terrain, want: impl Fn(i32) -> &'static str) {
    for (cx, cz) in [(0, 0), (-3, 7)] {
        let c = t.column(cx, cz, 0).expect("超平坦不用等数据");
        for y in t.height().ys() {
            // 一层只能有一种方块，再看它叫什么
            let first = c.get(0, y, 0);
            assert!((0..256).all(|i| c.get(i % 16, y, i / 16) == first), "区块 ({cx}, {cz}) 的 y = {y} 不是一种方块");
            assert_eq!(name_of(first), want(y), "区块 ({cx}, {cz}) 的 y = {y}");
        }
    }
}

/// world-generator / 厚平地和真实地球不变 / 厚平地
#[test]
fn flat_blocks() {
    let t = create(&Registry::builtin(), "rmc:thick_flat", None);
    assert_eq!((t.height().min_y(), t.height().height()), (0, 2048));
    check_layers(&t, |y| match y {
        0 => "minecraft:bedrock",
        1..=59 => "minecraft:stone",
        60..=62 => "minecraft:dirt",
        63 => "minecraft:grass_block",
        _ => "minecraft:air",
    });
}

/// 用这些层建超平坦，别的照默认的预设。
fn flat_with(layers: serde_json::Value) -> Result<Terrain, String> {
    let r = Registry::builtin();
    let mut p = r.preset("minecraft:flat").expect("自带的预设").clone();
    p.overworld.settings["settings"]["layers"] = layers;
    let generated = Default::default();
    let ctx = GeneratorContext { seed: 12345, settings: &p.overworld.settings, dimension: &p.overworld.dimension, jar: None, bare: &[], generated: &generated, table: None, biome_tags: &Default::default(), packs: &[] };
    r.create(p.id, p.overworld.clone(), &ctx)
}

/// world-generator / 超平坦照原版 / 默认的层
#[test]
fn vanilla_flat_layers() {
    let t = create(&Registry::builtin(), "minecraft:flat", None);
    assert_eq!((t.height().min_y(), t.height().height()), (-64, 384));
    check_layers(&t, |y| match y {
        -64 => "minecraft:bedrock",
        -63 | -62 => "minecraft:dirt",
        -61 => "minecraft:grass_block",
        _ => "minecraft:air",
    });
    // 远景的地面和近处的方块接得上
    let g = t.grounds(0, 0, 1, 1).expect("超平坦不用等数据")[0];
    assert_eq!((g.top, name_of(g.id).as_str(), name_of(g.fill).as_str()), (-61, "minecraft:grass_block", "minecraft:dirt"));
    assert!(g.water < g.top, "超平坦没有水面：{}", g.water);
}

/// world-generator / 超平坦照原版 / 设置里的层
#[test]
fn flat_layers_come_from_settings() {
    // 20 层：跨过一个区段
    let t = flat_with(json!([{ "block": "minecraft:stone", "height": 17 }, { "block": "minecraft:sand", "height": 3 }])).expect("层都认得");
    check_layers(&t, |y| match y {
        ..=-48 => "minecraft:stone",
        -47..=-45 => "minecraft:sand",
        _ => "minecraft:air",
    });
}

/// world-generator / 超平坦照原版 / 不对的层
#[test]
fn bad_flat_layers_are_errors() {
    let e = flat_with(json!([{ "block": "nobody:block", "height": 1 }])).err().expect("不认识的方块要报错");
    assert!(e.contains("nobody:block"), "报错里没有方块名：{e}");
    let e = flat_with(json!([{ "block": "minecraft:stone", "height": 385 }])).err().expect("比世界还高要报错");
    assert!(e.contains("385"), "报错里没有层数：{e}");
}
