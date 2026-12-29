//! 场景测试：vanilla-extra-variants（specs/vanilla-extra-variants/spec.md），不读官方 jar 的。

use crate::vanilla_extra::{finalized, kind, put, scene};
use modapi::{DVec3, Difficulty, Effect, EquipmentSlot, IVec3, Used, mob_flag};
use modtest::sim;
use modtest::{Game, RulesDir};
use sim::level::View;
use sim::mob::biome_spawns::{BiomeSpawns, SpawnModifiers};
use sim::mob::{Env, Mob, Mobs, types};
use std::sync::Arc;
use vanilla_extra::skeleton::SkeletonData;
use world::biome::{Biomes, Tags};
use world::climate::Climate;
use world::{AIR, BiomeKey, BlockId, LevelHeight};

/// 第 68 天的半夜：新月，累计过了 1512000 刻，普通难度的区域难度正好 2。
const LATE: i64 = 68 * 24_000 + 18_000;
const NOON: i64 = 6_000;

/// 玩家身上的 (效果, 几刻, 等级)。
fn effects(g: &Game) -> Vec<(Effect, i32, u8)> {
    g.player.vitals.effects.clone()
}

/// 走到玩家挨了第一下为止，每刻把玩家的血补满。
fn until_hurt(g: &mut Game, n: u32) {
    for _ in 0..n {
        g.mob_ticks(1);
        if !g.struck.is_empty() || !g.shot.is_empty() {
            return;
        }
    }
    panic!("{n} 刻里玩家没有挨打");
}

fn flood(g: &mut Game, c: IVec3, name: &str, high: i32) {
    for x in -1..=1 {
        for z in -1..=1 {
            // 石头比水高两格，浮着的爬不出去
            for y in 0..high.max(2) + 2 {
                let wall = x != 0 || z != 0;
                let b = if wall { world::STONE } else if y < high { modtest::block(name) } else { AIR };
                g.world.set(c + IVec3::new(x, y, z), b);
            }
        }
    }
}

/// 关在一格里的一只，四面是石头。
fn caged(name: &str, fill: &str, high: i32) -> (Game, RulesDir, u32, IVec3) {
    let (mut g, rules) = scene(LATE);
    g.prey = false;
    let c = IVec3::new(8, 64, 8);
    flood(&mut g, c, fill, high);
    let id = g.mobs.spawn(kind(name), c.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), false, false);
    (g, rules, id, c)
}

fn sounds(g: &Game, name: &str) -> usize {
    g.mobs.out.events.iter().filter(|e| format!("{e:?}").contains(name)).count()
}

// vanilla-extra-variants / 尸壳 / 打中让人饿
#[test]
fn husk_makes_you_hungry() {
    let (mut g, _rules) = scene(LATE);
    let id = put(&mut g, "husk", 3.0);
    g.mob_ticks(1);
    assert_eq!(g.mobs.difficulty_at(g.mobs.get(id).unwrap().pos).effective_difficulty() as i32, 2, "前提");
    until_hurt(&mut g, 200);
    assert_eq!(effects(&g), [(Effect::Hunger, 280, 0)]);
    // 手里有东西的不让人饿
    let (mut g, _rules) = scene(LATE);
    let id = put(&mut g, "husk", 3.0);
    g.mobs.get_mut(id).unwrap().set_item_slot(EquipmentSlot::MainHand, Some(modtest::stack("iron_sword", 1)));
    until_hurt(&mut g, 200);
    assert_eq!(effects(&g), []);
}

// vanilla-extra-variants / 尸壳 / 不怕太阳
#[test]
fn husk_does_not_burn() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let id = put(&mut g, "husk", 5.0);
    for _ in 0..600 {
        g.mob_ticks(1);
        assert!(!g.mobs.get(id).unwrap().on_fire());
    }
}

// vanilla-extra-variants / 尸壳 / 泡在水里变僵尸
#[test]
fn drowned_husk_turns_into_a_zombie() {
    let (mut g, _rules, id, c) = caged("husk", "water", 3);
    let gear = [(EquipmentSlot::MainHand, "iron_sword"), (EquipmentSlot::Chest, "minecraft:iron_chestplate")];
    for (slot, name) in gear {
        g.mobs.get_mut(id).unwrap().set_item_slot(slot, Some(modtest::stack(name, 1)));
    }
    g.mob_ticks(500);
    assert!(!g.mobs.get(id).unwrap().has(mob_flag::CONVERTING), "还没到 600 刻");
    let start = (501..=700).find(|_| {
        g.mob_ticks(1);
        g.mobs.get(id).unwrap().has(mob_flag::CONVERTING)
    });
    assert_eq!(start, Some(600));
    let took = (1..=400).find(|_| {
        g.mob_ticks(1);
        g.mobs.get(id).is_none()
    });
    assert_eq!(took, Some(301));
    let z: Vec<&Mob> = g.mobs.list.iter().collect();
    assert_eq!((z.len(), z[0].kind, z[0].cell().with_y(0)), (1, kind("zombie"), c.with_y(0)));
    for (slot, name) in gear {
        assert_eq!(z[0].item_by_slot(slot).map(|s| s.id), Some(modtest::stack(name, 1).id));
    }
    assert_eq!(sounds(&g, "entity.husk.converted_to_zombie"), 1);
}

// vanilla-extra-variants / 沉在水里 / 四格深的水
#[test]
fn undead_sink() {
    for (name, sinks) in [("zombie", true), ("skeleton", true), ("husk", true), ("creeper", false)] {
        let (mut g, _rules, id, _) = caged(name, "water", 4);
        g.mobs.get_mut(id).unwrap().pos.y = 66.0;
        g.mob_ticks(200);
        let m = g.mobs.get(id).unwrap();
        if sinks {
            assert!(m.pos.y == 64.0, "{name} 在 {}", m.pos.y);
        } else {
            assert!(m.eye().y > 67.0, "{name} 的眼睛在 {}", m.eye().y);
        }
    }
}

// vanilla-extra-variants / 带药效的箭 / 各带各的
#[test]
fn arrows_carry_effects() {
    for (name, want) in [("skeleton", None), ("stray", Some((Effect::Slowness, 600, 0))), ("bogged", Some((Effect::Poison, 100, 0))), ("parched", Some((Effect::Weakness, 600, 0)))] {
        let (mut g, _rules) = scene(LATE);
        finalized(&mut g, name, 6.0);
        until_hurt(&mut g, 600);
        assert_eq!(g.shot.len(), 1, "{name} 是射中的");
        assert_eq!(effects(&g), Vec::from_iter(want), "{name}");
    }
}

// vanilla-extra-variants / 带药效的箭 / 没伤到不加
#[test]
fn no_damage_no_effect() {
    let (mut g, _rules) = scene(LATE);
    finalized(&mut g, "stray", 6.0);
    for _ in 0..600 {
        // 刚挨过更重的一下：这一箭伤不到
        (g.player.vitals.cooldown, g.player.vitals.last_hurt) = (20, 1000.0);
        g.mob_ticks(1);
    }
    assert!(!g.shot.is_empty(), "前提：射中过");
    assert_eq!(effects(&g), []);
}

// vanilla-extra-variants / 带药效的箭：隔多久射一箭
#[test]
fn bogged_and_parched_shoot_slowly() {
    let shots = |name: &str, difficulty: Difficulty| {
        let (mut g, _rules) = scene(LATE);
        g.lv.difficulty = difficulty;
        finalized(&mut g, name, 6.0);
        let mut at = Vec::new();
        for t in 0..1000 {
            g.player.vitals.health = 20.0;
            let had = g.mobs.shots.iter().map(|s| s.id).max().unwrap_or(0);
            g.mob_ticks(1);
            at.extend(g.mobs.shots.iter().filter(|s| s.id > had).map(|_| t));
        }
        at.windows(2).map(|w| w[1] - w[0]).min().expect("射了几箭")
    };
    // 间隔以外还要拉弓 20 刻，最短的就是两样加起来
    let [normal, hard] = [Difficulty::Normal, Difficulty::Hard].map(|d| ["skeleton", "stray", "bogged", "parched"].map(|n| shots(n, d)));
    for (got, want) in normal.into_iter().zip([40, 40, 70, 70]).chain(hard.into_iter().zip([20, 20, 50, 50])) {
        assert!((want + 20..want + 25).contains(&got), "{normal:?} {hard:?}");
    }
}

// vanilla-extra-variants / 带药效的箭 / 焦骸不怕虚弱
#[test]
fn parched_ignores_weakness() {
    let (mut g, _rules) = scene(LATE);
    for (name, n) in [("parched", 0), ("stray", 1)] {
        let id = put(&mut g, name, 5.0);
        g.apply(vec![modapi::Cmd::AddMobEffect { mob: id, effect: modapi::MobEffectInstance::new(Effect::Weakness, 100, 0) }]);
        g.mob_ticks(1);
        assert_eq!(g.mobs.get(id).unwrap().effects.len(), n, "{name}");
    }
}

// vanilla-extra-variants / 骷髅变流浪者 / 冻够了
#[test]
fn frozen_skeleton_turns_into_a_stray() {
    let (mut g, _rules, id, _) = caged("skeleton", "powder_snow", 1);
    g.mobs.get_mut(id).unwrap().set_item_slot(EquipmentSlot::MainHand, Some(modtest::stack("bow", 1)));
    let count = |g: &mut Game, done: fn(Option<&Mob>) -> bool| {
        (1..=500).find(|_| {
            g.mob_ticks(1);
            done(g.mobs.get(id))
        })
    };
    let shaking = count(&mut g, |m| m.unwrap().has(mob_flag::CONVERTING));
    let gone = count(&mut g, |m| m.is_none());
    assert_eq!((shaking, gone), (Some(140), Some(301)));
    let m = &g.mobs.list[0];
    assert_eq!((g.mobs.list.len(), m.kind, m.item_by_slot(EquipmentSlot::MainHand).map(|s| s.name())), (1, kind("stray"), Some("bow")));
    assert_eq!(sounds(&g, "entity.skeleton.converted_to_stray"), 1);
}

// vanilla-extra-variants / 骷髅变流浪者 / 中途出来
#[test]
fn leaving_the_snow_starts_over() {
    let (mut g, _rules, id, c) = caged("skeleton", "powder_snow", 1);
    for fill in ["powder_snow", "air", "powder_snow"] {
        let b = if fill == "air" { AIR } else { modtest::block(fill) };
        g.world.set(c, b);
        g.mob_ticks(if fill == "air" { 5 } else { 100 });
        assert!(!g.mobs.get(id).unwrap().has(mob_flag::CONVERTING));
    }
    assert_eq!(g.mobs.get(id).unwrap().data::<SkeletonData>().unwrap().freezing.affliction_time, 99, "出来时是 −1");
}

// vanilla-extra-variants / 剪沼骸 / 剪一次（掉什么要读官方 jar，在 `vanilla_extra_jar`）
#[test]
fn bogged_is_sheared_once() {
    let (mut g, _rules) = scene(LATE);
    g.prey = false;
    let id = put(&mut g, "bogged", 2.0);
    let i = g.mobs.find(id).unwrap();
    let env = g.env();
    let mut shear = |held| g.mobs.interact(i, Some(held), &env, &|p| View::block(&g.world, p));
    assert!(matches!(shear("stick"), Used::Pass));
    assert!(matches!(shear("shears"), Used::Wear));
    assert!(matches!(shear("shears"), Used::Pass));
    g.mob_ticks(1);
    assert!(g.mobs.get(id).unwrap().has(mob_flag::SHEARED));
}

// vanilla-extra-variants / 洞穴蜘蛛 / 毒随难度
#[test]
fn cave_spider_poison() {
    for (d, want) in [(Difficulty::Easy, None), (Difficulty::Normal, Some(140)), (Difficulty::Hard, Some(300))] {
        let (mut g, _rules) = scene(LATE);
        g.lv.difficulty = d;
        let id = put(&mut g, "cave_spider", 3.0);
        assert_eq!(g.mobs.get(id).unwrap().health, 12.0);
        until_hurt(&mut g, 300);
        assert_eq!(effects(&g), Vec::from_iter(want.map(|t| (Effect::Poison, t, 0))), "{d:?}");
    }
}

const LAND: &str = "minecraft:dark_land";

/// 草方块平地，整片一个群系，每一格一样亮。
struct Plain {
    biomes: Arc<Biomes>,
    light: [u8; 2],
    /// 地面上那一层。
    cover: BlockId,
}

impl View for Plain {
    fn block(&self, p: IVec3) -> BlockId {
        match p.y {
            ..=63 => modtest::block("grass_block"),
            64 => self.cover,
            _ => AIR,
        }
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        if p.y > 63 { self.light } else { [0, 0] }
    }
    fn height(&self) -> LevelHeight {
        LevelHeight::new(-64, 384).unwrap()
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
    fn climate(&self, _: i32, _: i32) -> Climate {
        Climate::PLAINS
    }
    fn biome_at(&self, _: IVec3) -> Option<BiomeKey> {
        Some(BiomeKey::of(LAND))
    }
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        Some(&self.biomes)
    }
}

/// 半夜走 2000 刻，名单里只有 `name`，天空光是 `sky`，地上盖着 `cover`：生成了没有。
fn born_on(name: &str, sky: u8, cover: BlockId) -> bool {
    let (g, _rules) = scene(18_000);
    let json = format!(
        r##"{{"temperature": 0.8, "downfall": 0.4, "has_precipitation": true, "effects": {{"water_color": "#3f76e4"}}, "attributes": {{"minecraft:gameplay/natural_mob_spawns":
        {{"modifier": "overlay", "argument": {{"spawn_costs": {{}}, "spawns_by_category": {{"monster": [{{"type": "minecraft:{name}", "weight": 100, "count": 4}}]}}}}}}}}}}"##
    );
    let biomes = Arc::new(Biomes::from_json(&[(LAND, json.as_str())], Tags::new()).expect("假群系"));
    let w = Plain { biomes: biomes.clone(), light: [sky, 0], cover };
    let pos = DVec3::new(0.5, 64.0, 0.5);
    let env = Env { pos, eye: pos + DVec3::Y * 1.62, bbox: sim::Aabb::at_feet(pos, 0.6, 1.8), radius: 8, clock: 18_000, day: 18_000.0, ..g.env() };
    let mut m = Mobs::new(12345);
    m.use_biome_spawns(Arc::new(BiomeSpawns::build(&biomes, &SpawnModifiers::default(), types::all())));
    m.set_sky_darken(11);
    m.world.difficulty = Difficulty::Normal;
    for _ in 0..2000 {
        m.tick(&w, &env);
    }
    assert!(m.list.iter().all(|a| a.kind == kind(name)));
    !m.list.is_empty()
}

// vanilla-extra-variants / 自然生成 / 要看得见天
#[test]
fn surface_monsters_need_the_sky() {
    // 天空光 15 是露天；0 是屋顶下
    let got = ["husk", "stray", "parched", "bogged"].map(|n| (born_on(n, 15, AIR), born_on(n, 0, AIR)));
    assert_eq!(got, [(true, false), (true, false), (true, false), (true, true)]);
}

// vanilla-extra-variants / 自然生成 / 细雪里
#[test]
fn only_strays_spawn_in_powder_snow() {
    let snow = modtest::block("powder_snow");
    assert_eq!(["stray", "skeleton", "bogged"].map(|n| born_on(n, 15, snow)), [true, false, false]);
}

// vanilla-extra-variants / 沉在水里 / 走得上岸
#[test]
fn undead_walk_out_of_a_pond() {
    let (mut g, _rules) = scene(LATE);
    // 8 格外一个一格深、五格宽的水池（两格深的原版也走不出来）
    for x in 6..=10 {
        for z in -2..=2 {
            g.world.set(IVec3::new(x, 63, z), modtest::block("water"));
        }
    }
    let id = g.mobs.spawn(kind("zombie"), DVec3::new(8.5, 63.0, 0.5), false, false);
    g.mob_ticks(1);
    assert_eq!(g.mobs.get(id).unwrap().pos.y, 63.0, "前提：在水底");
    until_hurt(&mut g, 600);
}
