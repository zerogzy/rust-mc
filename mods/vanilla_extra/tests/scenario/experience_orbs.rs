//! 场景测试：打死生物给经验（openspec 变更 experience-orbs，specs/experience-orbs/spec.md「打死生物给经验」）。
//! 走 `game::Game` 收动作、走刻的那条路：玩家用 `Action::Attack` 打，读这一局里的经验球。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use crate::vanilla_extra::{kind, setup};
use game::access::EditWorld;
use game::{Action, Game, NoHost, Pointed};
use glam::DVec3;
use modapi::EquipmentSlot;
use modtest::sim;
use sim::Blocks;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::mob::Kind;
use sim::player::GameMode;
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

/// y < 64 是石头。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 玩家打生物时站的地方。
const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 生物放在玩家面前。
const NEAR: DVec3 = DVec3::new(0.5, 64.0, 2.0);
/// 打完站到这里：离经验球远过 8 格，不会把球吸走。
const AWAY: DVec3 = DVec3::new(60.5, 64.0, 0.5);

/// 半夜（僵尸不着火）的平地，生存玩家两手空着；不自然生成生物。
fn arena() -> (Game, Flat) {
    setup();
    let mut g = Game::new(FEET, GameMode::Survival);
    (g.player.on_ground, g.player.flying, g.spawned) = (true, false, true);
    g.inv = Default::default();
    assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
    let mut w = Flat::default();
    let o = g.execute("time set midnight", PermissionLevel::Gamemasters, &mut w);
    assert!(o.error.is_none(), "{:?}", o.error);
    (g, w)
}

fn tick(g: &mut Game, w: &mut Flat) {
    g.tick(w, &mut NoHost::default());
}

/// 各球点数乘个数的总和。
fn points(g: &Game) -> i32 {
    g.lv.orbs.iter().map(|o| o.value * o.count).sum()
}

fn dead(g: &Game, id: u32) -> bool {
    g.mobs.get(id).is_none_or(|m| !m.alive())
}

/// 在面前放一只快死的。
fn weak(g: &mut Game, kind: Kind, baby: bool) -> u32 {
    let id = g.mobs.spawn(kind, NEAR, baby, false);
    let m = g.mobs.get_mut(id).unwrap();
    (m.health, m.on_ground) = (0.1, true);
    assert_eq!(m.baby(), baby, "前提");
    id
}

/// 玩家空手打死面前这只，走一刻：掉出来的经验。
fn kill(g: &mut Game, w: &mut Flat, id: u32) -> i32 {
    g.lv.orbs.clear();
    g.inv = Default::default();
    g.player.pos = FEET;
    g.act(Action::Attack { entity: Pointed::Mob(id) }, w);
    g.player.pos = AWAY;
    tick(g, w);
    assert!(dead(g, id), "前提：打死了");
    assert_eq!(g.player.xp.total, 0, "前提：球没被捡走");
    points(g)
}

/// 打死 `n` 只没有装备的，每只给的点数。
fn kill_many(name: Kind, baby: bool, n: usize) -> Vec<i32> {
    let (mut g, mut w) = arena();
    (0..n)
        .map(|_| {
            let id = weak(&mut g, name, baby);
            let m = g.mobs.get(id).unwrap();
            assert!(EquipmentSlot::ALL.into_iter().all(|s| m.item_by_slot(s).is_none()), "前提：没有装备");
            kill(&mut g, &mut w, id)
        })
        .collect()
}

// ExperienceOrb.java:156–175 缓存目标只看距离和旁观状态。
#[test]
fn 死亡动画结束保留目标直到离线() {
    let (mut g, mut w) = arena();
    let mut orb = sim::orb::Orb::new(FEET + DVec3::X * 5.0, DVec3::ZERO, 3);
    orb.following = Some(g.id);
    g.lv.orbs.push(orb);
    g.player.vitals.health = 0.0;
    g.player.vitals.death_time = 21;
    tick(&mut g, &mut w);
    assert!(!g.lv.bodies.iter().any(|b| b.id == g.id));
    assert_eq!(g.lv.orbs[0].following, Some(g.id));
    g.lv.orbs[0].pos.x += 10000.0;
    g.lv.forget(g.id);
    assert_eq!(g.lv.orbs[0].following, None);
}

#[test]
fn 主人离线的驯狼击杀仍给经验() {
    let (mut g, mut w) = arena();
    let at = FEET + DVec3::X * 12.0;
    let id = g.mobs.spawn(kind("zombie"), at, false, false);
    let other = g.mobs.spawn(Kind::Wolf, at + DVec3::Z, false, false);
    let wolf = g.mobs.get_mut(other).unwrap();
    wolf.set(sim::mob::flag::TAME, true);
    wolf.owner = Some([1, 2, 3, 4]);
    let i = g.mobs.find(id).unwrap();
    assert!(g.mobs.hurt_from(&game::access::Sight(&w), i, 50.0, sim::vitals::Cause::Mob(Kind::Wolf), other, None, 0.0));
    assert_eq!(g.mobs.get(id).unwrap().player_credit, Some(([1, 2, 3, 4], 100)));
    tick(&mut g, &mut w);
    assert_eq!(points(&g), 5);
}

// experience-orbs / 打死生物给经验 / 各种生物（牛）
#[test]
fn 牛给一到三点() {
    let got = kill_many(Kind::Cow, false, 60);
    assert!(got.iter().all(|n| (1..=3).contains(n)), "{got:?}");
    assert!(got.contains(&1) && got.contains(&3), "两头都应出现过：{got:?}");
}

// experience-orbs / 打死生物给经验 / 各种生物（僵尸）
#[test]
fn 僵尸给五点() {
    let got = kill_many(kind("zombie"), false, 10);
    assert_eq!(got, [5; 10]);
}

// experience-orbs / 打死生物给经验 / 各种生物（小僵尸）
#[test]
fn 小僵尸给十二点() {
    let got = kill_many(kind("zombie"), true, 10);
    assert_eq!(got, [12; 10]);
}

// experience-orbs / 打死生物给经验 / 各种生物（小牛）
#[test]
fn 小牛没有经验() {
    let got = kill_many(Kind::Cow, true, 10);
    assert_eq!(got, [0; 10]);
}

// experience-orbs / 打死生物给经验 / 有装备
#[test]
fn 有装备的僵尸多给() {
    let (mut g, mut w) = arena();
    let got: Vec<i32> = (0..100)
        .map(|_| {
            let id = weak(&mut g, kind("zombie"), false);
            let m = g.mobs.get_mut(id).unwrap();
            m.set_item_slot(EquipmentSlot::Head, Stack::named("iron_helmet", 1));
            m.set_item_slot(EquipmentSlot::MainHand, Stack::named("iron_sword", 1));
            m.set_drop_chance(EquipmentSlot::Head, 0.0);
            m.set_drop_chance(EquipmentSlot::MainHand, 0.0);
            assert!(m.item_by_slot(EquipmentSlot::Head).is_some() && m.item_by_slot(EquipmentSlot::MainHand).is_some(), "前提：戴上、拿上了");
            assert!(m.drop_chances().0.iter().all(|&c| c <= 1.0), "前提：掉落几率不超过 1");
            kill(&mut g, &mut w, id)
        })
        .collect();
    assert!(got.iter().all(|n| (7..=11).contains(n)), "{got:?}");
    assert!(got.contains(&7) && got.contains(&11), "两头都应出现过：{got:?}");
}

// experience-orbs / 打死生物给经验 / 装备已经掉出来
#[test]
fn 掉出来的装备不再给经验() {
    for sword in [1.0, 0.0] {
        let (mut g, mut w) = arena();
        let id = weak(&mut g, kind("zombie"), false);
        let m = g.mobs.get_mut(id).unwrap();
        m.set_item_slot(EquipmentSlot::Head, Stack::named("iron_helmet", 1));
        m.set_item_slot(EquipmentSlot::MainHand, Stack::named("iron_sword", 1));
        m.set_drop_chance(EquipmentSlot::Head, 1.0);
        m.set_drop_chance(EquipmentSlot::MainHand, sword);
        let n = kill(&mut g, &mut w, id);
        let dropped = |name: &str| g.drops.list.iter().any(|d| d.stack.name() == name);
        assert!(dropped("iron_helmet"));
        assert_eq!(dropped("iron_sword"), sword == 1.0);
        if sword == 1.0 {
            assert_eq!(n, 5);
        } else {
            assert!((6..=8).contains(&n), "{n}");
        }
    }
}

// experience-orbs / 打死生物给经验 / 别的生物补刀也按玩家的归属先掉装备再算经验
#[test]
fn 狼补刀时头盔掉出不再给经验() {
    let (mut g, mut w) = arena();
    let at = FEET + DVec3::X * 12.0;
    let id = g.mobs.spawn(kind("zombie"), at, false, false);
    let other = g.mobs.spawn(Kind::Wolf, at + DVec3::Z, false, false);
    let m = g.mobs.get_mut(id).unwrap();
    m.set_item_slot(EquipmentSlot::Head, Stack::named("iron_helmet", 1));
    m.set_drop_chance(EquipmentSlot::Head, 1.0);
    let i = g.mobs.find(id).unwrap();
    assert!(g.mobs.hurt_from(&game::access::Sight(&w), i, 1.0, sim::vitals::Cause::PlayerAttack, g.id, None, 0.0));
    for _ in 0..11 {
        tick(&mut g, &mut w);
    }
    let i = g.mobs.find(id).unwrap();
    assert!(g.mobs.hurt_from(&game::access::Sight(&w), i, 50.0, sim::vitals::Cause::Mob(Kind::Wolf), other, None, 0.0));
    tick(&mut g, &mut w);
    assert!(dead(&g, id));
    assert!(g.drops.list.iter().any(|d| d.stack.name() == "iron_helmet"));
    assert_eq!(points(&g), 5);
}

/// 把这只提到 20 格高、只剩 1 点血，走到它摔死的那一刻：(用了几刻, 那一刻末的经验)。
fn fall_to_death(g: &mut Game, w: &mut Flat, id: u32) -> (u32, i32) {
    assert!(g.lv.orbs.is_empty(), "前提：还没有球");
    let m = g.mobs.get_mut(id).expect("前提：还在");
    assert!(m.alive(), "前提：还活着");
    m.pos.y = 84.0;
    (m.vel, m.on_ground, m.health) = (DVec3::ZERO, false, 1.0);
    for t in 1..=100 {
        tick(g, w);
        if dead(g, id) {
            assert_eq!(g.player.xp.total, 0, "前提：球没被捡走");
            return (t, points(g));
        }
    }
    panic!("100 刻没有摔死");
}

/// 玩家打一下（打不死），站远，过 `wait` 刻再让它摔死：(打了以后第几刻死的, 经验)。
fn hit_then_fall(wait: u32) -> (u32, i32) {
    let (mut g, mut w) = arena();
    let id = g.mobs.spawn(kind("zombie"), NEAR, false, false);
    g.mobs.get_mut(id).unwrap().on_ground = true;
    let full = g.mobs.get(id).unwrap().health;
    g.act(Action::Attack { entity: Pointed::Mob(id) }, &mut w);
    g.player.pos = AWAY;
    let m = g.mobs.get(id).unwrap();
    assert!(m.alive() && m.health < full && sim::mob::is_player(m.attacker), "前提：玩家打伤了它：{} / {full}，{}", m.health, m.attacker);
    for _ in 0..wait {
        tick(&mut g, &mut w);
    }
    let (t, xp) = fall_to_death(&mut g, &mut w, id);
    (wait + t, xp)
}

// experience-orbs / 打死生物给经验 / 谁打死的。先量同样高度的自由落体用时，再安排起跳时刻。
#[test]
fn 摔死归属逐刻边界() {
    let (fall, _) = hit_then_fall(0);
    assert!(fall < 50);
    for (at, expected) in [(50, 5), (99, 5), (100, 0), (101, 0), (150, 0)] {
        assert_eq!(hit_then_fall(at - fall), (at, expected), "挨打后第 {at} 刻摔死");
    }
}

// experience-orbs / 打死生物给经验 / 谁打死的（自己摔死）
#[test]
fn 自己摔死不给() {
    let (mut g, mut w) = arena();
    let id = g.mobs.spawn(kind("zombie"), NEAR, false, false);
    g.player.pos = AWAY;
    assert_eq!(fall_to_death(&mut g, &mut w, id).1, 0);
}

// experience-orbs / 打死生物给经验 / 谁打死的（打一下，50 刻后摔死）
#[test]
fn 打过不久摔死给经验() {
    let (at, xp) = hit_then_fall(30);
    assert!((31..=90).contains(&at), "前提：打了以后 100 刻以内死的：{at}");
    assert_eq!(xp, 5);
}

// experience-orbs / 打死生物给经验 / 谁打死的（打一下，150 刻后摔死）
#[test]
fn 打过很久摔死不给() {
    let (at, xp) = hit_then_fall(150);
    assert!(at > 150, "前提：{at}");
    assert_eq!(xp, 0);
}

// experience-orbs / 打死生物给经验 / 谁打死的（`mob_drops` 关着）
#[test]
fn 规则关着不给() {
    let (mut g, mut w) = arena();
    assert!(g.lv.game_rules.set(Rule::MOB_DROPS, 0));
    let id = weak(&mut g, kind("zombie"), false);
    assert_eq!(kill(&mut g, &mut w, id), 0);
}
