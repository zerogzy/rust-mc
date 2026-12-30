//! 场景测试：vanilla-extra-slime-bat（specs/vanilla-extra-slime-bat/spec.md），不读官方 jar 的。

use crate::vanilla_extra::{finalized, kind, put, scene};
use modapi::{Attribute, DVec3, Difficulty, Effect, IVec3, MobEffectInstance};
use modtest::sim;
use modtest::{Game, RulesDir};
use sim::level::View;
use sim::mob::biome_spawns::{BiomeSpawns, SpawnModifiers};
use sim::mob::{Env, Mob, Mobs, types};
use std::collections::BTreeMap;
use std::sync::Arc;
use vanilla_extra::bat::BatData;
use vanilla_extra::slime::{self, slime_chunk};
use world::biome::{Biomes, Tags};
use world::climate::Climate;
use world::{AIR, BiomeKey, BlockId, LevelHeight, STONE};

const NOON: i64 = 6_000;
const MIDNIGHT: i64 = 18_000;

/// 离玩家 `d` 格放一只这么大的。
fn sized(g: &mut Game, size: i32, d: f64) -> u32 {
    let id = put(g, "slime", d);
    slime::set_size(g.mobs.get_mut(id).unwrap(), size);
    id
}

fn heard(g: &Game, name: &str) -> usize {
    g.sounds().iter().filter(|s| s.0.contains(name)).count() + g.mobs.out.events.iter().filter(|e| format!("{e:?}").contains(name)).count()
}

// vanilla-extra-slime-bat / 史莱姆的大小 / 三种大小
#[test]
fn slimes_come_in_three_sizes() {
    let (mut g, _rules) = scene(NOON);
    let mut seen: BTreeMap<i32, u32> = BTreeMap::new();
    for _ in 0..200 {
        let id = finalized(&mut g, "slime", 5.0);
        let m = g.mobs.get(id).unwrap();
        let n = slime::size(m);
        assert!((m.width() - 0.52 * n as f64).abs() < 1e-6 && (m.height() - 0.52 * n as f64).abs() < 1e-6, "大小 {n}：{} × {}", m.width(), m.height());
        assert_eq!((m.health, m.max_hp()), ((n * n) as f32, (n * n) as f32));
        assert_eq!(m.attribute_value(Attribute::AttackDamage), n as f64);
        assert!((m.attribute_value(Attribute::MovementSpeed) - (0.2 + 0.1 * n as f64)).abs() < 1e-6);
        *seen.entry(n).or_default() += 1;
        g.mobs.list.retain(|m| m.id != id);
    }
    assert_eq!(seen.keys().copied().collect::<Vec<_>>(), [1, 2, 4], "{seen:?}");
}

// vanilla-extra-slime-bat / 史莱姆的大小 / 存了再读
#[test]
fn size_survives_a_save() {
    let (mut g, _rules) = scene(NOON);
    let id = sized(&mut g, 4, 5.0);
    g.mobs.get_mut(id).unwrap().health = 7.0;
    let saved = g.mobs.get(id).unwrap().save_ext();
    // 像读档那样：先放一只新的，读字段，再写血
    let id = put(&mut g, "slime", 5.0);
    let hooks = g.hooks.clone();
    let m = g.mobs.get_mut(id).unwrap();
    m.load_ext(&saved, &hooks);
    m.health = 7.0;
    assert_eq!((slime::size(m), m.health, m.max_hp()), (4, 7.0, 16.0));
    assert!((m.width() - 2.08).abs() < 1e-6, "{}", m.width());
}

// vanilla-extra-slime-bat / 史莱姆跳着走 / 追人
#[test]
fn slimes_hop_to_the_player() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = sized(&mut g, 2, 10.0);
    let (mut hops, mut slid, mut up, mut down) = (0, 0.0f64, false, 0);
    for _ in 0..600 {
        let a = g.mobs.get(id).unwrap().clone();
        g.mob_ticks(1);
        let b = g.mobs.get(id).unwrap();
        // 落地时还带着点冲劲，地面每刻留 0.546，6 刻以后就站定了：等下一跳的时候不往前走
        down = if b.on_ground { down + 1 } else { 0 };
        if down > 6 {
            slid = slid.max((b.pos - a.pos).with_y(0.0).length());
        }
        hops += (a.on_ground && !b.on_ground) as u32;
        up |= b.pos.y > 64.5;
        if !g.struck.is_empty() {
            assert!(hops >= 3 && up, "跳了 {hops} 下");
            assert!(slid < 0.01, "站着等的时候一刻滑了 {slid:.3} 格");
            return;
        }
    }
    panic!("600 刻没追上，跳了 {hops} 下");
}

// vanilla-extra-slime-bat / 史莱姆跳着走 / 摔下来
#[test]
fn slimes_take_fall_damage() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let id = sized(&mut g, 4, 6.0);
    let m = g.mobs.get_mut(id).unwrap();
    (m.pos.y, m.old.y) = (m.pos.y + 10.0, m.pos.y + 10.0);
    g.mob_ticks(60);
    let m = g.mobs.get(id).unwrap();
    // 标签 `fall_damage_immune` 里只有岩浆怪：10 格减 3 格，7 点
    assert!(m.pos.y < 66.0 && m.health == 9.0, "y {} 血 {}", m.pos.y, m.health);
    assert!(heard(&g, "entity.slime.squish") > 0, "落地的声音");
}

// vanilla-extra-slime-bat / 史莱姆碰着就打 / 大的小的
#[test]
fn only_big_slimes_hurt() {
    for (size, want) in [(4, Some(4.0)), (1, None)] {
        let (mut g, _rules) = scene(MIDNIGHT);
        sized(&mut g, size, 0.5);
        g.mob_ticks(40);
        assert_eq!(g.struck.first().map(|h| h.1), want, "大小 {size}");
        assert_eq!(heard(&g, "entity.slime.attack") > 0, want.is_some(), "大小 {size} 的声音");
    }
}

// vanilla-extra-slime-bat / 史莱姆碰着就打 / 没有 AI 的
#[test]
fn slimes_without_ai_do_not_hurt() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = sized(&mut g, 4, 0.5);
    g.mobs.get_mut(id).unwrap().set(sim::mob::flag::NO_AI, true);
    g.mob_ticks(40);
    assert!(g.struck.is_empty(), "{:?}", g.struck.first().map(|h| h.1));
}

/// 打死一只，走到它从表里没了为止；返回剩下的。
fn burst(g: &mut Game, id: u32) -> Vec<Mob> {
    g.kill(id, true);
    g.mob_ticks(25);
    assert!(g.mobs.get(id).is_none());
    std::mem::take(&mut g.mobs.list)
}

// vanilla-extra-slime-bat / 裂开 / 打死大的
#[test]
fn big_slimes_split() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let mut counts: BTreeMap<usize, u32> = BTreeMap::new();
    for i in 0..60 {
        let id = sized(&mut g, 4, 8.0);
        if i == 0 {
            g.mobs.get_mut(id).unwrap().effects.push(MobEffectInstance::new(Effect::Speed, 1000, 1));
        }
        let small = burst(&mut g, id);
        for m in &small {
            assert_eq!((slime::size(m), m.health, m.kind), (2, 4.0, kind("slime")));
            assert_eq!(m.effects.is_empty(), i != 0, "药水效果带过去");
        }
        *counts.entry(small.len()).or_default() += 1;
    }
    assert_eq!(counts.keys().copied().collect::<Vec<_>>(), [2, 3, 4], "{counts:?}");
}

// vanilla-extra-slime-bat / 裂开 / 打死小的
#[test]
fn small_slimes_just_die() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let id = sized(&mut g, 1, 8.0);
    assert!(burst(&mut g, id).is_empty());
}

// vanilla-extra-slime-bat / 史莱姆在哪生成 / 史莱姆区块
#[test]
fn slime_chunks_match_java() {
    // 数是用 java.util.Random 照 WorldgenRandom.seedSlimeChunk 跑出来的：(种子, 个数, 位置的哈希, 前几个)
    let table = [
        (1i64, 991, 4556095318273781564i64, [(-50, -28), (-50, 4), (-50, 8), (-50, 13), (-50, 26), (-50, 39)]),
        (-4172144997902289642, 985, -7781579781526080703, [(-50, -37), (-50, -14), (-50, -8), (-50, 9), (-50, 22), (-50, 25)]),
    ];
    for (seed, n, hash, first) in table {
        let all: Vec<(i32, i32)> = (-50..50).flat_map(|x| (-50..50).map(move |z| (x, z))).filter(|&(x, z)| slime_chunk(x, z, seed)).collect();
        let h = all.iter().fold(0i64, |h, &(x, z)| h.wrapping_mul(31).wrapping_add(((x + 50) * 100 + z + 50) as i64));
        assert_eq!((all.len(), h, &all[..6]), (n, hash, &first[..]));
    }
}

pub const LAND: &str = "minecraft:test_land";

/// 平地，`y` 以下都是 `floor`；`dark` 的地方上面盖着顶。
pub struct Flat {
    pub biomes: Arc<Biomes>,
    pub floor: BlockId,
    pub y: i32,
    pub roof: i32,
    pub light: [u8; 2],
}

impl View for Flat {
    fn block(&self, p: IVec3) -> BlockId {
        if p.y < self.y || p.y == self.roof { self.floor } else { AIR }
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        if p.y >= self.y { self.light } else { [0, 0] }
    }
    fn height(&self) -> LevelHeight {
        LevelHeight::new(-64, 384).unwrap()
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        self.roof.max(self.y)
    }
    fn climate(&self, _: i32, _: i32) -> Climate {
        Climate::PLAINS
    }
    fn biome_at(&self, _: IVec3) -> Option<BiomeKey> {
        Some(BiomeKey::of(LAND))
    }
    fn is_biome(&self, _: IVec3, name: &str) -> Option<bool> {
        Some(self.biomes.is(BiomeKey::of(LAND), name))
    }
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        Some(&self.biomes)
    }
}

/// 名单里只有这一种，普通难度，玩家站在 `y`，走 `n` 刻，生成了哪些。`tag`：群系带着的标签。
pub fn born<W: View>(name: &str, category: &str, clock: i64, tag: Option<&str>, n: u32, y: i32, land: impl FnOnce(Arc<Biomes>) -> W) -> Vec<Mob> {
    born_on(Difficulty::Normal, name, category, clock, tag, n, y, land)
}

/// 同上，难度自己给。
#[allow(clippy::too_many_arguments)]
pub fn born_on<W: View>(difficulty: Difficulty, name: &str, category: &str, clock: i64, tag: Option<&str>, n: u32, y: i32, land: impl FnOnce(Arc<Biomes>) -> W) -> Vec<Mob> {
    let (g, _rules) = scene(clock);
    let json = format!(
        r##"{{"temperature": 0.8, "downfall": 0.9, "has_precipitation": true, "effects": {{"water_color": "#3f76e4"}}, "attributes": {{"minecraft:gameplay/natural_mob_spawns":
        {{"modifier": "overlay", "argument": {{"spawn_costs": {{}}, "spawns_by_category": {{"{category}": [{{"type": "minecraft:{name}", "weight": 100, "count": 4}}]}}}}}}}}}}"##
    );
    let mut tags = Tags::new();
    if let Some(tag) = tag {
        tags.insert(tag.into(), vec![LAND.into()]);
    }
    let biomes = Arc::new(Biomes::from_json(&[(LAND, json.as_str())], tags).expect("假群系"));
    let w = land(biomes.clone());
    let pos = DVec3::new(0.5, y as f64, 0.5);
    let env = Env { pos, eye: pos + DVec3::Y * 1.62, bbox: sim::Aabb::at_feet(pos, 0.6, 1.8), radius: 8, clock, day: clock as f64, ..g.env() };
    let mut m = Mobs::new(12345);
    m.use_biome_spawns(Arc::new(BiomeSpawns::build(&biomes, &SpawnModifiers::default(), types::all())));
    m.set_sky_darken(11);
    m.world.difficulty = difficulty;
    for _ in 0..n {
        m.tick(&w, &env);
    }
    assert!(m.list.iter().all(|a| a.kind == kind(name)));
    m.list
}

// vanilla-extra-slime-bat / 史莱姆在哪生成 / 沼泽和月相
#[test]
fn swamp_slimes_follow_the_moon() {
    let night = |phase: i64, swamp: bool| {
        let tag = swamp.then_some("minecraft:allows_surface_slime_spawns");
        born("slime", "monster", phase * 24_000 + MIDNIGHT, tag, 1500, 64, |biomes| Flat { biomes, floor: modtest::block("grass_block"), y: 64, roof: -100, light: [15, 0] }).len()
    };
    assert!(night(0, true) > 0, "满月的沼泽");
    assert_eq!(night(4, true), 0, "新月的沼泽");
    assert_eq!(night(0, false), 0, "平原");
}

// vanilla-extra-slime-bat / 蝙蝠 / 在哪生成
#[test]
fn bats_spawn_in_caves() {
    let at = |floor: BlockId, roof: i32| born("bat", "ambient", NOON, None, 1500, 20, |biomes| Flat { biomes, floor, y: 20, roof, light: [0, 0] }).len();
    assert!(at(STONE, 24) > 0, "洞里的石头上");
    assert_eq!(at(modtest::block("grass_block"), 24), 0, "草方块上");
    assert_eq!(at(STONE, -100), 0, "地面上");
}

/// 头顶 `y` 67 有一块石头，下面挂着一只。
fn hanging(x: i32) -> (Game, RulesDir, u32, IVec3) {
    let (mut g, rules) = scene(MIDNIGHT);
    let p = IVec3::new(x, 67, 0);
    g.world.set(p, STONE);
    let id = g.mobs.spawn(kind("bat"), DVec3::new(x as f64 + 0.5, 66.1, 0.5), false, false);
    (g, rules, id, p)
}

fn resting(g: &Game, id: u32) -> bool {
    g.mobs.get(id).unwrap().data::<BatData>().unwrap().resting
}

// vanilla-extra-slime-bat / 蝙蝠 / 来人就飞
#[test]
fn bats_flee_from_people() {
    let (mut g, _rules, id, p) = hanging(10);
    let at = g.mobs.get(id).unwrap().pos;
    for _ in 0..100 {
        g.mob_ticks(1);
        assert!(resting(&g, id));
    }
    let m = g.mobs.get(id).unwrap();
    assert!((m.pos - at).with_y(0.0).length() < 1e-9 && (m.pos.y + m.height() - p.y as f64).abs() < 1e-6, "贴着上面那格：{}", m.pos);
    g.player.pos = DVec3::new(p.x as f64 - 1.0, 64.0, 0.5);
    g.mob_ticks(1);
    assert!(!resting(&g, id));
    assert!(heard(&g, "entity.bat.takeoff") > 0);
}

// vanilla-extra-slime-bat / 蝙蝠 / 拆掉方块
#[test]
fn bats_need_a_ceiling() {
    let (mut g, _rules, id, p) = hanging(10);
    g.mob_ticks(5);
    assert!(resting(&g, id), "前提：挂着");
    g.world.set(p, AIR);
    g.mob_ticks(1);
    assert!(!resting(&g, id));
    assert!(heard(&g, "entity.bat.takeoff") > 0);
}

// vanilla-extra-slime-bat / 蝙蝠 / 飞着
#[test]
fn bats_flutter_about() {
    let (mut g, _rules, id, p) = hanging(10);
    g.world.set(p, AIR);
    g.mob_ticks(2);
    let (mut far, mut still, mut turned) = (0.0f64, 0, 0);
    for _ in 0..200 {
        let a = g.mobs.get(id).unwrap().clone();
        g.mob_ticks(1);
        let b = g.mobs.get(id).unwrap();
        let d = b.pos.distance(a.pos);
        far = far.max(d);
        still += (d < 0.01) as u32;
        turned += ((b.yaw - a.yaw).abs() > 1.0) as u32;
    }
    assert!(far < 1.0 && still < 20 && turned > 20, "最快 {far:.2}，停了 {still} 刻，转了 {turned} 刻");
}
