//! 场景测试：模组登记生成器和世界预设（openspec 变更 vanilla-terrain，specs/world-generator/spec.md 的
//! 「注册生成器和世界预设」）。
//!
//! 这里走模组真正的登记入口：`ModDef::init` 里调 `Registrar::chunk_generator`、`world_preset`，用
//! `sim::hooks::build_all` / `build` 建，不装全局的注册表。直接用 `Registry` 的在 crates/world/tests/scenario/world_generator.rs。

use serde_json::json;
use sim::hooks::{Env, ModDef, Registrar, build, build_all};
use std::sync::Arc;
use world::generator::{ChunkGenerator, DimensionType, GeneratorContext, LevelStem, Registry};
use world::terrain_gen::Ground;
use world::{AIR, Column, Identifier, LevelHeight, STONE};

// ---------------- 测试模组 rmc_test_gen ----------------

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

/// 用生成器 `generator` 的主世界，维度类型最低 −16、高 64。
fn stem(generator: &str) -> LevelStem {
    let dimension = DimensionType::new(id("rmc_test_gen:low"), -16, 64).expect("−16、64 是对的高度");
    LevelStem { dimension, generator: id(generator), settings: json!({}) }
}

/// 只有初始化不一样的 `rmc_test_gen`。
fn test_mod(init: fn(&mut Registrar)) -> ModDef {
    ModDef { id: "rmc_test_gen", deps: &[], init }
}

/// 建这个模组，期望启动报错。`build` 和 `build_all` 都要报，返回两边的报错。
fn errors(m: &ModDef) -> [String; 2] {
    let a = build(&[m], &Env::default()).err().expect("build 应报错，结果通过了");
    let b = build_all(&[m], &Env::default()).err().expect("build_all 应报错，结果通过了");
    [a, b]
}

// ---------------- 注册生成器和世界预设 ----------------

fn init_slab_world(r: &mut Registrar) {
    r.chunk_generator("slab", slab);
    r.world_preset("slab_world", "测试", stem("rmc_test_gen:slab"));
}

/// world-generator / 注册生成器和世界预设 / 模组加一个预设
#[test]
fn mod_adds_a_preset() {
    let m = test_mod(init_slab_world);
    let built = build_all(&[&m], &Env::default()).unwrap_or_else(|e| panic!("rmc_test_gen 应通过启动检查：{e}"));
    let r = &built.generators;

    let ids: Vec<&str> = r.presets().iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["minecraft:normal", "minecraft:flat", "rmc_test_gen:slab_world"], "模组的预设排在自带的后面");

    let p = r.preset("rmc_test_gen:slab_world").expect("刚查过有这个预设");
    let generated = Default::default();
    let ctx = GeneratorContext {
        seed: 12345,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: None,
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    let t = r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("按 slab_world 建不了地形：{e}"));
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

fn init_slab_twice(r: &mut Registrar) {
    r.chunk_generator("slab", slab);
    r.chunk_generator("slab", slab);
}

/// world-generator / 注册生成器和世界预设 / 登记两次
#[test]
fn registering_twice_fails_startup() {
    for e in errors(&test_mod(init_slab_twice)) {
        assert!(e.contains("rmc_test_gen:slab"), "报错里没有 rmc_test_gen:slab：{e}");
    }
}

fn init_preset_twice(r: &mut Registrar) {
    r.chunk_generator("slab", slab);
    r.world_preset("slab_world", "测试", stem("rmc_test_gen:slab"));
    r.world_preset("slab_world", "测试", stem("rmc_test_gen:slab"));
}

/// world-generator / 注册生成器和世界预设（需求正文：同一个 id 登记两次报错，预设也一样）
#[test]
fn registering_a_preset_twice_fails_startup() {
    for e in errors(&test_mod(init_preset_twice)) {
        assert!(e.contains("rmc_test_gen:slab_world"), "报错里没有 rmc_test_gen:slab_world：{e}");
    }
}

fn init_lost_world(r: &mut Registrar) {
    r.world_preset("lost_world", "测试", stem("nobody:gen"));
}

/// world-generator / 注册生成器和世界预设 / 没登记的生成器
#[test]
fn preset_with_unknown_generator_fails_startup() {
    for e in errors(&test_mod(init_lost_world)) {
        for name in ["nobody:gen", "rmc_test_gen:lost_world"] {
            assert!(e.contains(name), "报错里没有 {name}：{e}");
        }
    }
}

// ---------------- 预设和生成器的别名（openspec 变更 earth-mod，specs/world-generator/spec.md） ----------------

fn init_alias_chain(r: &mut Registrar) {
    // 别名先登记，指向的名字后登记：和先后无关
    r.world_preset_alias(id("old:a"), id("old:b"));
    r.world_preset_alias(id("old:b"), id("rmc_test_gen:slab_world"));
    r.chunk_generator_alias(id("old:a"), id("old:b"));
    r.chunk_generator_alias(id("old:b"), id("rmc_test_gen:slab"));
    init_slab_world(r);
}

/// world-generator / 预设和生成器的别名 / 按别名找
#[test]
fn alias_chain_resolves() {
    let m = test_mod(init_alias_chain);
    let built = build_all(&[&m], &Env::default()).unwrap_or_else(|e| panic!("rmc_test_gen 应通过启动检查：{e}"));
    let r = &built.generators;
    let a = id("old:a");
    assert_eq!(r.preset("old:a").expect("按别名应查得到预设").id.as_str(), "rmc_test_gen:slab_world");
    assert_eq!(r.resolve_preset(a).as_str(), "rmc_test_gen:slab_world");
    assert!(r.has_generator(a), "按别名应查得到生成器");
    assert_eq!(r.resolve_generator(a).as_str(), "rmc_test_gen:slab");

    // design.md D2：按别名造出来的地形记的是新名字
    let s = stem("old:a");
    let generated = Default::default();
    let ctx = GeneratorContext {
        seed: 12345,
        settings: &s.settings,
        dimension: &s.dimension,
        jar: None,
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    let t = r.create(a, s.clone(), &ctx).unwrap_or_else(|e| panic!("按别名建不了地形：{e}"));
    assert_eq!((t.preset().as_str(), t.stem().generator.as_str()), ("rmc_test_gen:slab_world", "rmc_test_gen:slab"), "地形记的预设和生成器");
}

fn init_alias_of_known(r: &mut Registrar) {
    init_slab_world(r);
    r.world_preset_alias(id("minecraft:flat"), id("rmc_test_gen:slab_world"));
    r.chunk_generator_alias(id("minecraft:flat"), id("rmc_test_gen:slab"));
}

/// world-generator / 预设和生成器的别名 / 名字本身登记过
#[test]
fn registered_name_beats_alias() {
    let m = test_mod(init_alias_of_known);
    let built = build_all(&[&m], &Env::default()).unwrap_or_else(|e| panic!("rmc_test_gen 应通过启动检查：{e}"));
    let r = &built.generators;
    let flat = id("minecraft:flat");
    assert_eq!(r.preset("minecraft:flat").expect("自带的预设").id, flat);
    assert_eq!(r.resolve_preset(flat), flat);
    assert_eq!(r.resolve_generator(flat), flat, "生成器也一样");
}

fn init_preset_alias_twice(r: &mut Registrar) {
    r.world_preset_alias(id("old:a"), id("minecraft:flat"));
    r.world_preset_alias(id("old:a"), id("minecraft:normal"));
}

fn init_generator_alias_twice(r: &mut Registrar) {
    r.chunk_generator_alias(id("old:a"), id("minecraft:flat"));
    r.chunk_generator_alias(id("old:a"), id("minecraft:noise"));
}

fn init_same_alias_again(r: &mut Registrar) {
    for _ in 0..2 {
        r.world_preset_alias(id("old:a"), id("minecraft:flat"));
        r.chunk_generator_alias(id("old:a"), id("minecraft:flat"));
    }
}

/// world-generator / 预设和生成器的别名 / 指向两个名字
#[test]
fn alias_to_two_names_fails_startup() {
    for init in [init_preset_alias_twice, init_generator_alias_twice] as [fn(&mut Registrar); 2] {
        for e in errors(&test_mod(init)) {
            assert!(e.contains("old:a"), "报错里没有 old:a：{e}");
        }
    }
    // 对照：两次指向同一个名字不算错，上面报错是因为名字不同
    if let Err(e) = build(&[&test_mod(init_same_alias_again)], &Env::default()) {
        panic!("两次指向同一个名字应通过：{e}");
    }
}

fn init_preset_alias_loop(r: &mut Registrar) {
    r.world_preset_alias(id("old:a"), id("old:b"));
    r.world_preset_alias(id("old:b"), id("old:a"));
}

fn init_generator_alias_loop(r: &mut Registrar) {
    r.chunk_generator_alias(id("old:a"), id("old:b"));
    r.chunk_generator_alias(id("old:b"), id("old:a"));
}

/// world-generator / 预设和生成器的别名 / 绕成圈
#[test]
fn alias_loop_fails_startup() {
    for init in [init_preset_alias_loop, init_generator_alias_loop] as [fn(&mut Registrar); 2] {
        for e in errors(&test_mod(init)) {
            for name in ["old:a", "old:b"] {
                assert!(e.contains(name), "报错里没有 {name}：{e}");
            }
        }
    }
}

// ---------------- 点名官方的结构集（openspec 变更 vanilla-extra-villages，specs/vanilla-structures/spec.md） ----------------

/// vanilla-structures / 读数据包和模组 jar 里的结构（需求正文：模组用 `enable_structure_sets` 点名）。
/// 建出来的世界启用了哪些在 `crates/world/tests/scenario/vanilla_structures_data.rs` 里查。
#[test]
fn mod_names_official_structure_sets() {
    let none = test_mod(init_slab_world);
    let built = build_all(&[&none], &Env::default()).unwrap_or_else(|e| panic!("rmc_test_gen 应通过启动检查：{e}"));
    assert!(built.generators.structure_sets().is_empty(), "没点名时应当是空的");

    let m = test_mod(|r| {
        r.enable_structure_sets(&["minecraft:villages", "minecraft:nope"]);
        r.enable_structure_sets(&["minecraft:villages"]);
    });
    let built = build_all(&[&m], &Env::default()).unwrap_or_else(|e| panic!("官方 jar 里有没有这个名字，建世界时才知道：{e}"));
    let names: Vec<&str> = built.generators.structure_sets().iter().map(|s| s.as_str()).collect();
    assert_eq!(names, ["minecraft:nope", "minecraft:villages"], "点了两次的只算一次");

    for e in errors(&test_mod(|r| r.enable_structure_sets(&["Not An Id"]))) {
        assert!(e.contains("Not An Id"), "报错里没有写错的名字：{e}");
    }
}
