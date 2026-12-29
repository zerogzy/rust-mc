//! 场景测试：能力 biome-spawns（openspec 变更 vanilla-biome-spawns），不读本机文件的部分。
//!
//! 群系是现写的几个假群系（[`biome`]），世界是一片平地（[`World`]：y = 63 是地面，下面泥土）。
//! 和官方 jar 对照的场景在 `vanilla_biomes.rs`，企鹅的在 `mods/waddles/tests/scenario_waddles_spawn.rs`。

use glam::{DVec3, IVec3};
use modtest::testgen::{self, Pack};
use serde_json::{Value, json};
use sim::hooks::Built;
use sim::level::View;
use sim::mob::biome_spawns::{BiomeSpawns, SpawnModifiers};
use sim::mob::types::{self, MobCategory};
use sim::mob::{Env, Kind, Mobs};
use std::sync::Arc;
use world::biome::{Biomes, SpawnBox, SpawnEntry, SpawnOverride, Tags, neoforge_tags};
use world::climate::Climate;
use world::{AIR, BiomeKey, BlockId, LevelHeight};

const SEED: u64 = 12345;

/// 一个假群系的 json：`creature` 名单（类型, 权重, 几只），区块生成时放动物的概率。
fn biome(creatures: &[(&str, u32, u32)], probability: f32) -> String {
    let list: Vec<Value> = creatures.iter().map(|&(t, w, n)| json!({ "type": t, "weight": w, "count": n })).collect();
    json!({
        "temperature": 0.8, "downfall": 0.4, "has_precipitation": true, "effects": { "water_color": "#3f76e4" },
        "attributes": {
            "minecraft:gameplay/natural_mob_spawns": { "modifier": "overlay", "argument": { "spawn_costs": {}, "spawns_by_category": { "creature": list } } },
            "minecraft:gameplay/creature_world_gen_spawn_probability": probability,
        },
    })
    .to_string()
}

fn biomes(list: &[(&str, String)], tags: Tags) -> Arc<Biomes> {
    let list: Vec<(&str, &str)> = list.iter().map(|(n, t)| (*n, t.as_str())).collect();
    Arc::new(Biomes::from_json(&list, tags).expect("假群系"))
}

fn spawns(b: &Arc<Biomes>) -> Arc<BiomeSpawns> {
    Arc::new(BiomeSpawns::build(b, &SpawnModifiers::default(), types::all()))
}

/// 平地。`of` 说一格是哪个群系，`ground` 说 y = 63 是什么。
struct World<B, G> {
    biomes: Arc<Biomes>,
    of: B,
    ground: G,
}

impl<B: Fn(IVec3) -> &'static str + Sync, G: Fn(i32, i32) -> &'static str + Sync> View for World<B, G> {
    fn block(&self, p: IVec3) -> BlockId {
        match p.y {
            64.. => AIR,
            63 => modtest::block((self.ground)(p.x, p.z)),
            _ => modtest::block("dirt"),
        }
    }
    fn height(&self) -> LevelHeight {
        LevelHeight::new(-64, 384).unwrap()
    }
    fn roof(&self, _x: i32, _z: i32) -> i32 {
        64
    }
    fn climate(&self, _x: i32, _z: i32) -> Climate {
        Climate::PLAINS
    }
    fn biome_at(&self, p: IVec3) -> Option<BiomeKey> {
        Some(BiomeKey::of((self.of)(p)))
    }
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        Some(&self.biomes)
    }
}

fn player(pos: DVec3) -> Env {
    testgen::install();
    let rules = modtest::RulesDir::new();
    let g = modtest::Game::new(&modtest::OWN_MODS, rules.path()).expect("建一局");
    Env { pos, eye: pos + DVec3::Y * 1.62, bbox: sim::Aabb::at_feet(pos, 0.6, 1.8), radius: 8, day: 6000.0, ..g.env() }
}

/// 站在原点上方：离地面上哪一格都远过 24 格，自然生成不受距离限制。
fn above() -> Env {
    player(DVec3::new(0.5, 100.0, 0.5))
}

fn grass(_: i32, _: i32) -> &'static str {
    "grass_block"
}

const SHEEP: &str = "minecraft:sheep_land";
const PIG: &str = "minecraft:pig_land";

/// x < 0 只有羊，x ≥ 0 只有猪。
fn split(p: IVec3) -> &'static str {
    if p.x < 0 { SHEEP } else { PIG }
}

fn two(probability: f32) -> Arc<Biomes> {
    testgen::install();
    biomes(&[(SHEEP, biome(&[("minecraft:sheep", 1, 4)], probability)), (PIG, biome(&[("minecraft:pig", 1, 4)], probability))], Tags::new())
}

// biome-spawns / 群系的名单 / 抽中引擎没有的生物
#[test]
fn unknown_mob_spawns_nothing() {
    testgen::install();
    let b = biomes(&[("minecraft:horses", biome(&[("minecraft:horse", 5, 4)], 0.9))], Tags::new());
    let s = spawns(&b);
    let list = s.get(BiomeKey::of("minecraft:horses")).unwrap().of(MobCategory::Creature);
    assert_eq!((list.len(), list[0].id.as_str(), list[0].kind, list[0].weight), (1, "minecraft:horse", None, 5), "马留在名单里占着权重");
    let w = World { biomes: b, of: |_| "minecraft:horses", ground: grass };
    let mut m = Mobs::new(SEED);
    for i in 0..200 {
        m.spawn_original(&w, (i % 20, i / 20), &s, &[above()]);
    }
    assert_eq!(m.count(), 0);
}

// biome-spawns / 按所在的群系生成 / 两个群系各生各的
#[test]
fn each_biome_spawns_its_own() {
    let b = two(0.5);
    let s = spawns(&b);
    let w = World { biomes: b, of: split, ground: grass };
    let mut m = Mobs::new(SEED);
    for i in 0..144 {
        m.spawn_original(&w, (i % 12 - 6, i / 12 - 6), &s, &[above()]);
    }
    let count = |k: Kind, left: bool| m.list.iter().filter(|a| a.kind == k && (a.pos.x < 0.0) == left).count();
    assert!(count(Kind::Sheep, true) > 20 && count(Kind::Pig, false) > 20, "羊 {}、猪 {}", count(Kind::Sheep, true), count(Kind::Pig, false));
    assert_eq!((count(Kind::Sheep, false), count(Kind::Pig, true)), (0, 0));
    assert_eq!(count(Kind::Sheep, true) + count(Kind::Pig, false), m.count(), "没有别的种类");
}

// biome-spawns / 按所在的群系生成 / 两个群系各生各的（之后每刻的自然生成）
#[test]
fn natural_spawning_asks_the_biome_at_the_spot() {
    let b = two(0.0);
    let s = spawns(&b);
    let w = World { biomes: b, of: split, ground: grass };
    let mut m = Mobs::new(SEED);
    m.use_biome_spawns(s);
    let (env, mut born) = (above(), [0; 2]);
    for _ in 0..60 {
        // 每 400 刻才轮到动物一次；清掉已有的，免得到了上限
        m.list.clear();
        for _ in 0..400 {
            m.tick(&w, &env);
        }
        for a in &m.list {
            // 刚生出来，还没走开
            assert!(a.kind == if a.pos.x < 0.0 { Kind::Sheep } else { Kind::Pig }, "{:?} 在 {}", a.kind, a.pos);
            born[(a.kind == Kind::Pig) as usize] += 1;
        }
    }
    assert!(born[0] > 0 && born[1] > 0, "羊 {}、猪 {}", born[0], born[1]);
}

// biome-spawns / 按所在的群系生成 / 走开再回来
#[test]
fn same_seed_same_animals() {
    let b = two(0.5);
    let s = spawns(&b);
    let w = World { biomes: b, of: split, ground: grass };
    let run = |before: usize| {
        let mut m = Mobs::new(SEED);
        for i in 0..before as i32 {
            m.spawn_original(&w, (100 + i, 0), &s, &[above()]);
        }
        m.list.clear();
        for i in 0..36 {
            m.spawn_original(&w, (i % 6, i / 6), &s, &[above()]);
        }
        m.list.iter().map(|a| (a.kind, a.pos.to_array(), a.age, a.color)).collect::<Vec<_>>()
    };
    let first = run(0);
    assert!(first.len() > 10, "{}", first.len());
    assert_eq!(first, run(7), "之前放过别的区块，这几个区块放出来的也一样");
}

// biome-spawns / 按所在的群系生成 / 走开再回来（夜里回来也一样：雪地上没有草方块，要看亮度）
#[test]
fn night_does_not_change_the_first_animals() {
    testgen::install();
    let b = biomes(&[("minecraft:foxes", biome(&[("minecraft:fox", 1, 4)], 0.5))], Tags::new());
    let s = spawns(&b);
    let w = World { biomes: b, of: |_| "minecraft:foxes", ground: |_, _| "snow_block" };
    let run = |dark: u8| {
        let mut m = Mobs::new(SEED);
        m.set_sky_darken(dark);
        for i in 0..36 {
            m.spawn_original(&w, (i % 6, i / 6), &s, &[above()]);
        }
        m.list.iter().map(|a| (a.kind, a.pos.to_array(), a.age)).collect::<Vec<_>>()
    };
    let day = run(0);
    assert!(day.len() > 10, "{}", day.len());
    assert_eq!(day, run(11));
}

// biome-spawns / 按所在的群系生成 / 动物的上限
#[test]
fn creature_cap_holds() {
    let b = two(0.0);
    let s = spawns(&b);
    let w = World { biomes: b, of: split, ground: grass };
    let env = above();
    let run = |cows: i32| {
        let mut m = Mobs::new(SEED);
        m.use_biome_spawns(s.clone());
        for i in 0..cows {
            m.spawn(Kind::Cow, DVec3::new(i as f64 * 3.0 - 15.0, 64.0, 0.5), false, false);
        }
        for _ in 0..4000 {
            m.tick(&w, &env);
        }
        m.list.iter().filter(|a| a.kind != Kind::Cow).count()
    };
    assert_eq!(run(10), 0, "已经有 10 只");
    assert!(run(0) > 0, "对照：一只没有时会生成");
}

// biome-spawns / 按所在的群系生成 / 离玩家太近
#[test]
fn nothing_within_24_blocks() {
    let b = two(0.0);
    let s = spawns(&b);
    let run = |r: i32| {
        let w = World { biomes: b.clone(), of: split, ground: move |x: i32, z: i32| if x * x + z * z < r * r { "grass_block" } else { "water" } };
        let mut m = Mobs::new(SEED);
        m.use_biome_spawns(s.clone());
        let env = player(DVec3::new(0.5, 64.0, 0.5));
        for _ in 0..40000 {
            m.tick(&w, &env);
        }
        m.count()
    };
    assert_eq!(run(22), 0);
    assert!(run(100) > 0, "对照：草地大过 24 格时会生成");
}

/// 整片都是一个大结构（逐片的盒子是 x ≥ 0 那一半）的世界，别的照转。
struct Inside<W>(W, Vec<SpawnBox>);

impl<W: View> View for Inside<W> {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.block(p)
    }
    fn height(&self) -> LevelHeight {
        self.0.height()
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        self.0.roof(x, z)
    }
    fn climate(&self, x: i32, z: i32) -> Climate {
        self.0.climate(x, z)
    }
    fn biome_at(&self, p: IVec3) -> Option<BiomeKey> {
        self.0.biome_at(p)
    }
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        self.0.biome_data()
    }
    fn spawn_boxes(&self, _cx: i32, _cz: i32) -> &[SpawnBox] {
        &self.1
    }
}

/// 只有羊的世界，套上换掉 `category` 名单的结构，走 24000 刻；每 400 刻清一次，免得到了上限。
fn in_structure(category: &str, full: bool, spawns: Vec<SpawnEntry>, land: String) -> Vec<(Kind, f64)> {
    testgen::install();
    let b = biomes(&[(SHEEP, land)], Tags::new());
    let s = self::spawns(&b);
    let half = 1000;
    let o = SpawnOverride { category: category.into(), full, spawns };
    let one = SpawnBox { overrides: Arc::from([o]), bounds: [[-half; 3], [half; 3]], pieces: vec![[[0, -half, -half], [half; 3]]] };
    let w = Inside(World { biomes: b, of: |_| SHEEP, ground: grass }, vec![one]);
    let mut m = Mobs::new(SEED);
    m.use_biome_spawns(s);
    let (env, mut born) = (above(), Vec::new());
    for _ in 0..60 {
        m.list.clear();
        for _ in 0..400 {
            m.tick(&w, &env);
        }
        born.extend(m.list.iter().map(|a| (a.kind, a.pos.x)));
    }
    born
}

fn sheep_land() -> String {
    biome(&[("minecraft:sheep", 1, 4)], 0.0)
}

fn one_pig() -> Vec<SpawnEntry> {
    vec![SpawnEntry { kind: "minecraft:pig".into(), weight: 1, count: [1, 1] }]
}

// biome-spawns / 结构换掉名单 / 逐片的
#[test]
fn structure_pieces_replace_the_list() {
    let born = in_structure("creature", false, one_pig(), sheep_land());
    let count = |k: Kind, right: bool| born.iter().filter(|b| b.0 == k && (b.1 >= 0.0) == right).count();
    assert!(count(Kind::Pig, true) > 0 && count(Kind::Sheep, false) > 0, "{born:?}");
    assert_eq!((count(Kind::Pig, false), count(Kind::Sheep, true)), (0, 0));
}

// biome-spawns / 结构换掉名单 / 空的名单不许生成
#[test]
fn empty_structure_list_forbids_spawning() {
    assert_eq!(in_structure("creature", true, Vec::new(), sheep_land()), []);
    // 对照：空的是别的分类，羊照样生成
    assert!(!in_structure("monster", true, Vec::new(), sheep_land()).is_empty());
}

// biome-spawns / 结构换掉名单 / 群系里没有的分类
#[test]
fn structure_adds_a_category_no_biome_uses() {
    let born = in_structure("ambient", true, one_pig(), biome(&[], 0.0));
    assert!(born.iter().any(|b| b.0 == Kind::Pig), "{born:?}");
}

fn modified(b: &Arc<Biomes>, p: Pack) -> BiomeSpawns {
    let built: Built = p.build();
    BiomeSpawns::build(b, &built.spawn_modifiers, types::all())
}

fn creatures(s: &BiomeSpawns, name: &str) -> Vec<(String, u32, [u32; 2])> {
    s.get(BiomeKey::of(name)).unwrap_or_else(|| panic!("没有 {name}")).of(MobCategory::Creature).iter().map(|e| (e.id.clone(), e.weight, e.count)).collect()
}

/// 羊 12、猪 10 的几个群系，标签是 NeoForge 自带的加上 `minecraft:is_forest`。
fn farm() -> Arc<Biomes> {
    testgen::install();
    let j = biome(&[("minecraft:sheep", 12, 4), ("minecraft:pig", 10, 4)], 0.1);
    let mut tags = neoforge_tags();
    tags.insert("minecraft:is_forest".into(), vec!["minecraft:forest".into()]);
    biomes(&["minecraft:forest", "minecraft:plains", "minecraft:snowy_plains"].map(|n| (n, j.clone())), tags)
}

// biome-spawns / 群系修改器按真正的群系 / 删掉一种
#[test]
fn removes_from_real_biomes() {
    let base = |n: &str, w| (n.to_string(), w, [4, 4]);
    let p = Pack::new().modifier("no_sheep", json!({ "type": "neoforge:remove_spawns", "biomes": "#minecraft:is_forest", "entity_types": "minecraft:sheep" }));
    let s = modified(&farm(), p);
    assert_eq!(creatures(&s, "minecraft:forest"), [base("minecraft:pig", 10)]);
    assert_eq!(creatures(&s, "minecraft:plains"), [base("minecraft:sheep", 12), base("minecraft:pig", 10)]);
}

// biome-spawns / 群系修改器按真正的群系（先做完全部添加，再做删除；NeoForge 自带的 `c:` 标签）
#[test]
fn adds_by_neoforge_tag_then_removes() {
    let critter = json!({ "type": "rmc_test_g:critter", "weight": 7, "count": { "type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 3 } });
    let p = Pack::new()
        // 文件名排在前面，照样要等全部加完
        .modifier("a_remove", json!({ "type": "neoforge:remove_spawns", "biomes": "minecraft:forest", "entity_types": "rmc_test_g:critter" }))
        .modifier("b_add", json!({ "type": "neoforge:add_spawns", "biomes": ["#c:is_snowy", "minecraft:forest"], "spawners": critter }));
    let s = modified(&farm(), p);
    assert_eq!(creatures(&s, "minecraft:snowy_plains").last().unwrap(), &("rmc_test_g:critter".to_string(), 7, [2, 3]));
    assert_eq!(creatures(&s, "minecraft:snowy_plains").len(), 3);
    assert_eq!((creatures(&s, "minecraft:plains").len(), creatures(&s, "minecraft:forest").len()), (2, 2));
}
