//! 场景测试：能力 monsters（openspec 变更 vanilla-extra-mobs，specs/monsters/spec.md）。
//!
//! 用测试怪物 `rmc_test_ai:lurker`：血 20，没有 Goal，生成规则是 `check_monster_spawn_rules`。晒太阳的场景要真的僵尸，
//! 在 `mods/vanilla_extra/tests/scenario/vanilla_extra.rs`；存档读回的在 `crates/server/src/world/save.rs`。

use glam::{DVec3, IVec3};
use modtest::testai::LURKER;
use modtest::testgen;
use modtest::{Game, RulesDir};
use serde_json::json;
use sim::gamerules::Difficulty;
use sim::item::Stack;
use sim::level::{Event, View};
use sim::mob::biome_spawns::{BiomeSpawns, SpawnModifiers};
use sim::mob::types::{self, EquipmentSlot};
use sim::mob::{Env, Kind, Mobs};
use sim::vitals::Cause;
use std::sync::Arc;
use world::biome::{Biomes, Tags};
use world::climate::Climate;
use world::{AIR, BiomeKey, BlockId, LevelHeight, STONE};

const DARK_LAND: &str = "minecraft:dark_land";

/// 草方块平地，整片一个群系，名单里只有测试怪物。每一格一样亮。
struct Plain {
    biomes: Arc<Biomes>,
    light: [u8; 2],
}

impl View for Plain {
    fn block(&self, p: IVec3) -> BlockId {
        match p.y {
            64.. => AIR,
            63 => modtest::block("grass_block"),
            _ => modtest::block("dirt"),
        }
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        if p.y >= 64 { self.light } else { [0, 0] }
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
    fn biome_at(&self, _p: IVec3) -> Option<BiomeKey> {
        Some(BiomeKey::of(DARK_LAND))
    }
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        Some(&self.biomes)
    }
}

fn game() -> (Game, RulesDir) {
    testgen::install();
    let rules = RulesDir::new();
    let g = Game::new(&modtest::OWN_MODS, rules.path()).expect("建一局");
    (g, rules)
}

fn lurker() -> Kind {
    testgen::install();
    Kind::named(LURKER).expect("测试怪物")
}

/// 在平地上走 2000 刻，每 100 刻记下新放出来的离玩家多远、清掉（免得到了上限）。
fn born(clock: i64, darken: u8, block_light: u8, difficulty: Difficulty) -> Vec<f64> {
    let kind = lurker();
    let json = json!({
        "temperature": 0.8, "downfall": 0.4, "has_precipitation": true, "effects": { "water_color": "#3f76e4" },
        "attributes": { "minecraft:gameplay/natural_mob_spawns": { "modifier": "overlay", "argument": { "spawn_costs": {}, "spawns_by_category": { "monster": [{ "type": LURKER, "weight": 100, "count": 4 }] } } } },
    })
    .to_string();
    let biomes = Arc::new(Biomes::from_json(&[(DARK_LAND, json.as_str())], Tags::new()).expect("假群系"));
    let w = Plain { biomes: biomes.clone(), light: [15, block_light] };
    let (g, _rules) = game();
    let pos = DVec3::new(0.5, 64.0, 0.5);
    let env = Env { pos, eye: pos + DVec3::Y * 1.62, bbox: sim::Aabb::at_feet(pos, 0.6, 1.8), radius: 8, clock, day: clock as f64, ..g.env() };
    let mut m = Mobs::new(12345);
    m.use_biome_spawns(Arc::new(BiomeSpawns::build(&biomes, &SpawnModifiers::default(), types::all())));
    m.set_sky_darken(darken);
    m.world.difficulty = difficulty;
    let mut out = Vec::new();
    for _ in 0..20 {
        for _ in 0..100 {
            m.tick(&w, &env);
        }
        assert!(m.list.iter().all(|a| a.kind == kind), "名单里只有测试怪物");
        out.extend(m.list.iter().map(|a| a.pos.distance(pos)));
        m.list.clear();
    }
    out
}

const MIDNIGHT: i64 = 18_000;

// monsters / 暗处生成 / 夜里在露天生成
#[test]
fn spawns_outside_at_night() {
    let d = born(MIDNIGHT, 11, 0, Difficulty::Normal);
    assert!(!d.is_empty(), "夜里应放出怪物");
    // 一群里后面几只也各自看距离；没有 Goal，放下来不会走近
    assert!(d.iter().all(|&d| d > 24.0), "{d:?}");
}

// monsters / 暗处生成 / 白天露天不生成
#[test]
fn nothing_outside_by_day() {
    assert_eq!(born(6000, 0, 0, Difficulty::Normal), Vec::<f64>::new());
}

// monsters / 暗处生成 / 有灯不生成
#[test]
fn nothing_near_lamps() {
    assert_eq!(born(MIDNIGHT, 11, 1, Difficulty::Normal), Vec::<f64>::new());
}

// monsters / 暗处生成 / 和平难度不生成
#[test]
fn nothing_when_peaceful() {
    assert_eq!(born(MIDNIGHT, 11, 0, Difficulty::Peaceful), Vec::<f64>::new());
}

fn put(g: &mut Game, pos: DVec3) -> u32 {
    g.mobs.spawn(lurker(), pos, false, false)
}

/// 离玩家水平 `d` 格的地面上。
fn off(g: &Game, d: f64) -> DVec3 {
    g.player.pos + DVec3::X * d
}

// monsters / 走远了消失 / 超过 128 格
#[test]
fn gone_beyond_128() {
    let (mut g, _rules) = game();
    let at = off(&g, 130.0);
    let id = put(&mut g, at);
    g.mob_ticks(1);
    assert!(g.mobs.get(id).is_none());
    // 对照：近一点的留着。这一局只算玩家身边 4 个区块，再远的引擎早就不留了，所以把范围开大
    let env = Env { radius: 8, ..g.env() };
    let near = [126.0, 130.0].map(|d| {
        let at = off(&g, d);
        put(&mut g, at)
    });
    g.mobs.tick(&g.world, &env);
    assert_eq!(near.map(|id| g.mobs.get(id).is_some()), [true, false]);
}

// monsters / 走远了消失 / 近处的留着
#[test]
fn near_ones_stay() {
    let (mut g, _rules) = game();
    let at = off(&g, 20.0);
    let id = put(&mut g, at);
    g.mob_ticks(3000);
    assert!(g.mobs.get(id).is_some());
}

// 走远了消失：32 格外 600 刻没动静以后每刻 1/800，几千刻里一定会没
#[test]
fn idle_ones_fade_beyond_32() {
    let (mut g, _rules) = game();
    let ids: Vec<u32> = (0..20)
        .map(|i| {
            // 都在这一局算的 64 格以内
            let at = off(&g, 45.0) + DVec3::Z * i as f64;
            put(&mut g, at)
        })
        .collect();
    let left = |g: &Game| ids.iter().filter(|&&i| g.mobs.get(i).is_some()).count();
    // 亮处每刻多算 2：200 刻就满 600，所以先看 190 刻
    g.mob_ticks(190);
    assert_eq!(left(&g), 20, "没满 600 不消失");
    g.mob_ticks(6000);
    assert_eq!(left(&g), 0);
}

// monsters / 走远了消失 / 刷怪蛋放的一样消失
#[test]
fn egg_mobs_despawn_too() {
    let (mut g, _rules) = game();
    let at = off(&g, 3.0);
    let id = g.spawn_egg(lurker(), at).expect("放得下");
    g.mob_ticks(1);
    assert!(g.mobs.get(id).is_some());
    g.player.pos.x += 133.0;
    g.mob_ticks(1);
    assert!(g.mobs.get(id).is_none());
}

// monsters / 着火 / 烧到时间
#[test]
fn burns_for_its_time() {
    let (mut g, _rules) = game();
    let at = off(&g, 5.0);
    let id = put(&mut g, at);
    g.mobs.get_mut(id).unwrap().ignite(160);
    g.mob_ticks(1);
    assert!(g.mobs.get(id).unwrap().on_fire());
    g.mob_ticks(199);
    let m = g.mobs.get(id).unwrap();
    assert_eq!((m.health, m.on_fire()), (12.0, false));
}

// monsters / 着火 / 进水就灭
#[test]
fn water_puts_it_out() {
    let (mut g, _rules) = game();
    let at = off(&g, 5.0).floor() + DVec3::new(0.5, 0.0, 0.5);
    let id = put(&mut g, at);
    g.mobs.get_mut(id).unwrap().ignite(160);
    g.mob_ticks(2);
    assert!(g.mobs.get(id).unwrap().on_fire());
    let c = at.floor().as_ivec3();
    for x in -2..=2 {
        for z in -2..=2 {
            g.world.set(c + IVec3::new(x, 0, z), modtest::block("water"));
        }
    }
    g.mob_ticks(2);
    assert!(!g.mobs.get(id).unwrap().on_fire());
}

// monsters / 着火 / 出了岩浆还在烧
#[test]
fn keeps_burning_after_lava() {
    let (mut g, _rules) = game();
    let at = off(&g, 5.0).floor() + DVec3::new(0.5, 0.0, 0.5);
    let id = put(&mut g, at);
    let c = at.floor().as_ivec3();
    let fill = |g: &mut modtest::Game, block| {
        for x in -2..=2 {
            for z in -2..=2 {
                g.world.set(c + IVec3::new(x, 0, z), block);
            }
        }
    };
    fill(&mut g, modtest::block("lava"));
    // 碰着什么每 10 刻看一次（`Mobs::hazards`），轮到哪一刻看编号
    for _ in 0..10 {
        g.mob_ticks(1);
        if g.mobs.get(id).unwrap().on_fire() {
            break;
        }
    }
    let m = g.mobs.get(id).unwrap();
    assert_eq!((m.health, m.on_fire()), (16.0, true), "前提：岩浆烫了一下，点着了");
    fill(&mut g, world::AIR);
    g.mob_ticks(299);
    assert!(g.mobs.get(id).unwrap().on_fire(), "15 秒是 300 刻");
    g.mob_ticks(1);
    let m = g.mobs.get(id).unwrap();
    // 第一下（还剩 300 刻时）在岩浆那一下的无敌时间里，不扣
    assert_eq!((m.health, m.on_fire()), (2.0, false));
}

const SWORD: &str = "iron_sword";

// monsters / 手里的东西 / 被玩家打死才掉
#[test]
fn gear_drops_only_for_players() {
    let (mut g, _rules) = game();
    let at = off(&g, 5.0);
    let mut swords = [0; 2];
    for i in 0..1000 {
        let by_player = i % 2 == 0;
        let id = put(&mut g, at);
        g.mobs.get_mut(id).unwrap().set_item_slot(EquipmentSlot::MainHand, Stack::named(SWORD, 1));
        let got = if by_player {
            g.kill(id, true)
        } else {
            let from = g.mobs.out.events.len();
            let i = g.mobs.find(id).unwrap();
            g.mobs.hurt_from(&g.world, i, 1000.0, Cause::Fall, 0, None, 0.0);
            g.mobs.out.events.drain(from..).filter_map(|e| if let Event::Throw { stack, .. } | Event::Pop { stack, .. } = e { Some(stack) } else { None }).collect()
        };
        assert!(!g.mobs.get(id).is_some_and(|m| m.alive()));
        swords[by_player as usize] += got.iter().filter(|s| s.name() == SWORD).count();
        g.mobs.list.clear();
    }
    assert!((25..=65).contains(&swords[1]), "玩家打死 500 只掉了 {} 把", swords[1]);
    assert_eq!(swords[0], 0);
}

/// 从 `from` 朝 +x 射一箭，不带偏差，每刻 1.6 格。返回箭的编号。
fn arrow(g: &mut Game, from: DVec3) -> u32 {
    let at = from - DVec3::Y * 1.5;
    let id = put(g, at);
    let by = g.mobs.get(id).unwrap().clone();
    let item = world::reg().item("arrow").or_else(|| world::reg().item("stick")).unwrap();
    g.mobs.shoot_arrow(&by, item, from, DVec3::X, 1.6, 0.0, 1.6)
}

fn shot(g: &Game, id: u32) -> Option<sim::mob::Shot> {
    g.mobs.shots.iter().find(|s| s.id == id).cloned()
}

// monsters / 射箭 / 打中玩家
#[test]
fn arrow_hits_the_player() {
    let (mut g, _rules) = game();
    g.prey = true;
    let from = g.player.pos + DVec3::new(-10.0, 1.5, 0.0);
    let id = arrow(&mut g, from);
    let hp = g.player.vitals.health;
    g.mob_ticks(20);
    assert!(shot(&g, id).is_none(), "箭没有了");
    assert_eq!(g.shot.len(), 1, "{:?}", g.shot);
    let (cause, damage, at) = g.shot[0];
    assert_eq!((cause.id(), cause.kind_id()), ("arrow", "minecraft:arrow"));
    // 基础伤害 1.6 × 2 + 三角分布(0.22, 0.57)，乘上每刻一格半，向上取整
    assert!((4.0..=7.0).contains(&damage) && damage.fract() == 0.0, "{damage}");
    assert!(at.x < g.player.pos.x, "从射来的那边推开");
    assert!(g.player.vitals.health < hp);
}

/// 5 格外立一面石头墙，朝它射，走到扎住。返回 (箭, 墙上那一格)。
fn in_wall(g: &mut Game) -> (u32, IVec3) {
    let from = g.player.pos + DVec3::new(0.0, 1.5, 20.0);
    let wall = from.floor().as_ivec3() + IVec3::X * 5;
    for y in -1..=1 {
        g.world.set(wall + IVec3::Y * y, STONE);
    }
    let id = arrow(g, from);
    for _ in 0..10 {
        g.mob_ticks(1);
        if shot(g, id).unwrap().arrow.unwrap().in_ground {
            break;
        }
    }
    let s = shot(g, id).unwrap();
    assert!(s.arrow.clone().unwrap().in_ground, "{s:?}");
    assert_eq!(s.vel, DVec3::ZERO);
    assert!((s.pos.x - (wall.x as f64 - 0.05)).abs() < 1e-6, "停在墙面外面一点点：{} 墙 {}", s.pos.x, wall.x);
    let hit = IVec3::new(wall.x, s.pos.y.floor() as i32, wall.z);
    (id, hit)
}

// monsters / 射箭 / 扎在方块里
#[test]
fn arrow_sticks_then_vanishes() {
    let (mut g, _rules) = game();
    let (id, _) = in_wall(&mut g);
    let at = shot(&g, id).unwrap().pos;
    g.mob_ticks(1199);
    assert_eq!(shot(&g, id).expect("还在").pos, at);
    g.mob_ticks(2);
    assert!(shot(&g, id).is_none());
}

// monsters / 射箭 / 墙没了
#[test]
fn arrow_falls_when_the_block_goes() {
    let (mut g, _rules) = game();
    let (id, hit) = in_wall(&mut g);
    g.mob_ticks(5);
    let at = shot(&g, id).unwrap().pos;
    g.world.set(hit, AIR);
    g.mob_ticks(10);
    let s = shot(&g, id).unwrap();
    assert!(s.pos.y < at.y - 1.0, "{} → {}", at.y, s.pos.y);
}

// monsters / 区域难度 / 待得越久越难
#[test]
fn local_difficulty_grows_with_time_spent() {
    let (mut g, _rules) = game();
    g.lv.difficulty = Difficulty::Normal;
    // 第 68 天是新月（68 % 8 = 4），累计 1632000 刻，过了 1512000
    g.lv.clock = 68 * 24_000;
    g.mob_ticks(1);
    let [near, far] = [DVec3::new(8.0, 64.0, 8.0), DVec3::new(808.0, 64.0, 8.0)];
    g.mobs.inhabited.insert((0, 0), 3_600_000);
    let at = |p: DVec3| g.mobs.difficulty_at(p).effective_difficulty();
    assert_eq!((at(near), at(far)), (3.5, 2.0));
}

// monsters / 区域难度 / 只记玩家附近的
#[test]
fn time_spent_counts_near_players_only() {
    let (mut g, _rules) = game();
    g.mob_ticks(100);
    assert_eq!(g.mobs.inhabited.get(&(0, 0)), Some(&100));
    assert_eq!(g.mobs.inhabited.get(&(20, 0)), None);
    // 区块中心离玩家不到 128 格：玩家在 0.5，第 7 块的中心在 120，第 8 块在 136
    assert_eq!((g.mobs.inhabited.contains_key(&(7, 0)), g.mobs.inhabited.contains_key(&(8, 0))), (true, false));
}
