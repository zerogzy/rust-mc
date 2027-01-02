//! 场景测试：玩家拉弓射箭（openspec 变更 player-bow，specs/player-bow/spec.md）。走 `game::Game` 收动作、走刻的那条路，和玩家平常一样。

use crate::vanilla_extra::{kind, setup};
use game::access::EditWorld;
use game::{Action, Game, NoHost, PlayerAct, Someone};
use glam::{DVec3, IVec3};
use modtest::sim;
use sim::Blocks;
use sim::commands::Me;
use sim::gamerules::Rule;
use sim::item::{Slot, Stack};
use sim::mob::{PLAYER, Pickup, Shot};
use sim::player::{GameMode, Player};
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

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

/// 站在平地上、朝南平视，主手拿弓；`arrows` 支箭放在第 10 格。
fn archer(mode: GameMode, arrows: u8) -> (Game, Flat) {
    setup();
    let mut g = Game::new(FEET, mode);
    (g.player.on_ground, g.player.flying, g.spawned) = (true, false, true);
    (g.player.x_rot, g.player.y_rot) = (0.0, 0.0);
    g.inv = Default::default();
    g.inv.items[0] = st("bow", 1);
    g.inv.items[9] = Stack::named("arrow", arrows).filter(|_| arrows > 0);
    g.set_me(Me::new("甲", 1));
    g.lv.game_rules.set(Rule::SPAWN_MOBS, 0);
    (g, Flat::default())
}

fn ticks(g: &mut Game, w: &mut Flat, n: u32) {
    for _ in 0..n {
        g.tick_all(w, &mut [] as &mut [(u32, NoHost)]);
    }
}

fn release(g: &mut Game, w: &mut Flat) {
    g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, w);
}

/// 按住 `held` 刻再松手，走到箭射出来那一刻。
fn shoot(g: &mut Game, w: &mut Flat, held: u32) {
    g.act(Action::UseItem, w);
    ticks(g, w, held);
    release(g, w);
    ticks(g, w, 1);
}

fn arrows(g: &Game) -> Vec<Shot> {
    g.mobs.shots.iter().filter(|s| s.arrow.is_some()).cloned().collect()
}

fn count(g: &Game, slot: usize) -> u8 {
    g.inv.items[slot].clone().map_or(0, |s| s.count)
}

fn person(name: &str, uuid: u128, pos: DVec3) -> Someone {
    let mut s = Someone::new(Me::new(name, uuid), GameMode::Survival);
    s.player = Player::new(pos, GameMode::Survival);
    (s.player.on_ground, s.spawned) = (true, true);
    s
}

// player-bow / 拉弓射箭 / 射手离线后不把飞行中的箭算给复用编号的人
#[test]
fn 射手离线清掉飞行中箭的归属() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    shoot(&mut g, &mut w, 20);
    assert_eq!(arrows(&g)[0].arrow.as_ref().unwrap().owner, g.id);
    g.mobs.forget(g.id);
    assert_eq!(arrows(&g)[0].arrow.as_ref().unwrap().owner, 0);
}

// player-bow / 拉弓射箭 / 拉满
#[test]
fn full_draw() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    shoot(&mut g, &mut w, 20);
    let [s] = &arrows(&g)[..] else { panic!("应有一支箭，有 {}", g.mobs.shots.len()) };
    // 射出来以后至多走了一刻（乘 0.99）
    assert!((2.9..3.1).contains(&s.vel.length()), "{:?}", s.vel);
    assert!(s.vel.z > 2.9 && s.vel.x.abs() < 0.1, "朝着看的方向：{:?}", s.vel);
    let a = s.arrow.clone().unwrap();
    assert!(a.crit && a.pickup == Pickup::Allowed, "{a:?}");
    assert_eq!((count(&g, 9), g.inv.items[0].clone().unwrap().damage), (4, 1));
}

// player-bow / 拉弓射箭 / 点一下就松
#[test]
fn tap_does_nothing() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    shoot(&mut g, &mut w, 2);
    ticks(&mut g, &mut w, 3);
    assert!(arrows(&g).is_empty());
    assert_eq!((count(&g, 9), g.inv.items[0].clone().unwrap().damage), (5, 0));
}

// player-bow / 拉弓射箭 / 拉到一半
#[test]
fn half_draw() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    shoot(&mut g, &mut w, 10);
    let [s] = &arrows(&g)[..] else { panic!("应有一支箭") };
    assert!((1.15..1.35).contains(&s.vel.length()), "{:?}", s.vel);
    assert!(!s.arrow.clone().unwrap().crit);
}

// player-bow / 拉弓射箭 / 换了手里的东西
#[test]
fn switching_slots_cancels() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    g.act(Action::UseItem, &mut w);
    ticks(&mut g, &mut w, 20);
    g.inv.selected = 3;
    ticks(&mut g, &mut w, 1);
    release(&mut g, &mut w);
    ticks(&mut g, &mut w, 2);
    assert!(arrows(&g).is_empty());
    assert_eq!(count(&g, 9), 5);
}

// player-bow / 用哪支箭 / 没有箭
#[test]
fn no_arrows_no_draw() {
    let (mut g, mut w) = archer(GameMode::Survival, 0);
    g.act(Action::UseItem, &mut w);
    ticks(&mut g, &mut w, 1);
    assert!(g.hands_on.eating.is_none(), "拉不开");
}

// player-bow / 用哪支箭 / 副手有箭
#[test]
fn offhand_arrows_go_first() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    g.inv.offhand = st("arrow", 2);
    shoot(&mut g, &mut w, 20);
    assert_eq!(arrows(&g).len(), 1);
    assert_eq!((g.inv.offhand.clone().unwrap().count, count(&g, 9)), (1, 5));
}

/// 一叠迅捷之箭。
fn swift(n: u8) -> Stack {
    Stack { count: n, ..crate::potions::filled("tipped_arrow", "swiftness") }
}

// player-bow / 用哪支箭 / 药箭在前面（反过来放就射普通的）
#[test]
fn the_first_kind_of_arrow_goes() {
    for tipped_first in [true, false] {
        let (mut g, mut w) = archer(GameMode::Survival, 0);
        let (tipped, plain) = if tipped_first { (9, 10) } else { (10, 9) };
        g.inv.items[tipped] = Some(swift(5));
        g.inv.items[plain] = st("arrow", 5);
        shoot(&mut g, &mut w, 20);
        let [s] = &arrows(&g)[..] else { panic!("应有一支箭") };
        let want = if tipped_first { swift(1) } else { st("arrow", 1).unwrap() };
        let a = s.arrow.as_ref().unwrap();
        assert_eq!((s.item, &a.stack, a.pickup), (want.id, &want, Pickup::Allowed));
        assert_eq!((count(&g, tipped), count(&g, plain)), if tipped_first { (4, 5) } else { (5, 4) });
    }
}

// player-bow / 用哪支箭 / 药箭在前面（创造模式：射出去的是它，不扣）
#[test]
fn creative_shoots_the_tipped_arrow_and_keeps_it() {
    let (mut g, mut w) = archer(GameMode::Creative, 0);
    g.inv.items[9] = Some(swift(5));
    g.inv.items[10] = st("arrow", 5);
    shoot(&mut g, &mut w, 20);
    let [s] = &arrows(&g)[..] else { panic!("应有一支箭") };
    let a = s.arrow.as_ref().unwrap();
    assert_eq!((s.item, &a.stack, a.pickup), (swift(1).id, &swift(1), Pickup::CreativeOnly));
    assert_eq!((&g.inv.items[9], &g.inv.items[10]), (&Some(swift(5)), &st("arrow", 5)));
}

// player-bow / 用哪支箭 / 创造模式
#[test]
fn creative_needs_no_arrows() {
    let (mut g, mut w) = archer(GameMode::Creative, 0);
    shoot(&mut g, &mut w, 20);
    let [s] = &arrows(&g)[..] else { panic!("应有一支箭") };
    assert_eq!(s.arrow.clone().unwrap().pickup, Pickup::CreativeOnly);
    assert_eq!(g.inv.items[0].clone().unwrap().damage, 0);
}

// player-bow / 玩家的箭 / 打中僵尸
#[test]
fn hits_a_zombie() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    let id = g.mobs.spawn(kind("zombie"), DVec3::new(0.5, 64.0, 5.5), false, false);
    shoot(&mut g, &mut w, 20);
    ticks(&mut g, &mut w, 5);
    let m = g.mobs.get(id).unwrap();
    // 6 点到 10 点，僵尸有 2 点护甲
    assert!(m.health < 15.0, "{}", m.health);
    assert_eq!(m.target, PLAYER);
    assert!(arrows(&g).is_empty(), "打中了就没了");
}

// player-bow / 玩家的箭 / 射死了掉东西
#[test]
fn kills_count_as_the_players() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    let id = g.mobs.spawn(kind("zombie"), DVec3::new(0.5, 64.0, 5.5), false, false);
    let m = g.mobs.get_mut(id).unwrap();
    m.health = 1.0;
    shoot(&mut g, &mut w, 20);
    ticks(&mut g, &mut w, 5);
    let m = g.mobs.get(id).expect("刚死，还没消失");
    assert!(!m.alive());
    assert!(sim::mob::is_player(m.attacker), "算玩家打死的：{}", m.attacker);
}

// player-bow / 玩家的箭 / 朝天上射
#[test]
fn falls_back_on_the_archer() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    g.player.x_rot = -90.0;
    let full = g.player.vitals.health;
    // 有散布，落下来不一定正好在头上：多射几支，前面几刻一定打不到自己
    let mut hit = false;
    for _ in 0..30 {
        g.inv.items[9] = st("arrow", 5);
        shoot(&mut g, &mut w, 12);
        ticks(&mut g, &mut w, 3);
        assert!(g.player.vitals.health >= full, "刚射出去就打到自己");
        for _ in 0..90 {
            ticks(&mut g, &mut w, 1);
            hit |= g.player.vitals.health < full;
        }
        if hit {
            return;
        }
    }
    panic!("30 支都没落到头上");
}

// player-bow / 玩家的箭（打别的玩家，规则 pvp 关着打不伤）
#[test]
fn hits_other_players() {
    for pvp in [true, false] {
        let (mut g, mut w) = archer(GameMode::Survival, 5);
        g.lv.game_rules.set(Rule::PVP, pvp as i32);
        let other = g.join(person("乙", 2, DVec3::new(0.5, 64.0, 6.5)));
        ticks(&mut g, &mut w, 80);
        let was = g.body_of(other).unwrap().vitals.health;
        shoot(&mut g, &mut w, 20);
        ticks(&mut g, &mut w, 5);
        let now = g.body_of(other).unwrap().vitals.health;
        assert_eq!(now < was, pvp, "pvp {pvp}：{was} → {now}");
    }
}

/// 射一支到脚前的地上，等它不抖了。
fn stuck(mode: GameMode) -> (Game, Flat) {
    let (mut g, mut w) = archer(mode, 1);
    g.player.x_rot = 40.0;
    shoot(&mut g, &mut w, 20);
    ticks(&mut g, &mut w, 15);
    let [s] = &arrows(&g)[..] else { panic!("应有一支箭") };
    assert!(s.arrow.clone().unwrap().in_ground, "前提：扎在地上");
    (g, w)
}

fn walk_over(g: &mut Game, w: &mut Flat) {
    let at = arrows(g)[0].pos;
    g.player.pos = DVec3::new(at.x, 64.0, at.z);
    ticks(g, w, 2);
}

// player-bow / 捡箭 / 捡回来
#[test]
fn picks_the_arrow_up() {
    let (mut g, mut w) = stuck(GameMode::Survival);
    assert_eq!(count(&g, 9), 0, "前提：箭用掉了");
    walk_over(&mut g, &mut w);
    assert!(arrows(&g).is_empty());
    let n: u32 = g.inv.items.iter().flatten().filter(|s| s.name() == "arrow").map(|s| s.count as u32).sum();
    assert_eq!(n, 1);
}

// player-bow / 捡箭 / 捡回药箭
#[test]
fn a_tipped_arrow_comes_back_the_same() {
    let (mut g, mut w) = archer(GameMode::Survival, 0);
    g.inv.items[9] = Some(swift(3));
    g.player.x_rot = 40.0;
    shoot(&mut g, &mut w, 20);
    ticks(&mut g, &mut w, 15);
    let [s] = &arrows(&g)[..] else { panic!("应有一支箭") };
    assert!(s.arrow.as_ref().unwrap().in_ground, "前提：扎在地上");
    assert_eq!(g.inv.items[9], Some(swift(2)), "前提：用掉一支");
    walk_over(&mut g, &mut w);
    assert!(arrows(&g).is_empty());
    assert_eq!(g.inv.items[9], Some(swift(3)), "和没射过的叠在一起");
    assert_eq!(g.inv.items.iter().flatten().count(), 2, "只有弓和这一叠");
}

// player-bow / 捡箭 / 骷髅的箭
#[test]
fn leaves_mob_arrows() {
    let (mut g, mut w) = stuck(GameMode::Survival);
    for s in &mut g.mobs.shots {
        s.arrow.as_mut().unwrap().pickup = Pickup::Disallowed;
    }
    walk_over(&mut g, &mut w);
    assert_eq!(arrows(&g).len(), 1);
}

// player-bow / 捡箭 / 创造模式射的
#[test]
fn creative_arrows_are_for_creative() {
    let (mut g, mut w) = stuck(GameMode::Creative);
    let had = count(&g, 9);
    g.player.set_mode(GameMode::Survival);
    walk_over(&mut g, &mut w);
    assert_eq!(arrows(&g).len(), 1, "生存模式捡不起来");
    g.player.set_mode(GameMode::Creative);
    walk_over(&mut g, &mut w);
    assert!(arrows(&g).is_empty(), "创造模式捡得起来");
    assert_eq!(count(&g, 9), had, "不多一支");
}

// player-bow / 捡箭 / 物品栏满了
#[test]
fn full_inventory_leaves_it() {
    let (mut g, mut w) = stuck(GameMode::Survival);
    for s in g.inv.items.iter_mut().filter(|s| s.is_none()) {
        *s = st("stone", 64);
    }
    walk_over(&mut g, &mut w);
    assert_eq!(arrows(&g).len(), 1);
}

// player-bow / 拉弓的样子 / 视野收窄
#[test]
fn drawing_narrows_the_view() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    ticks(&mut g, &mut w, 20);
    assert_eq!(g.player.fov_modifier, 1.0);
    g.act(Action::UseItem, &mut w);
    ticks(&mut g, &mut w, 10);
    let half = g.player.fov_modifier;
    assert!((0.96..0.99).contains(&half), "拉到一半只收一点：{half}");
    ticks(&mut g, &mut w, 30);
    assert!((g.player.fov_modifier - 0.85).abs() < 1e-3, "拉满收到 0.85：{}", g.player.fov_modifier);
    release(&mut g, &mut w);
    ticks(&mut g, &mut w, 20);
    assert!((g.player.fov_modifier - 1.0).abs() < 1e-3, "松了回来：{}", g.player.fov_modifier);
}

// player-bow / 拉弓的样子：主手选了左手，弓和两只胳膊都换边
#[test]
fn left_handers_draw_on_the_left() {
    let (g, _rules) = crate::vanilla_extra::game();
    modtest::client::assert_hands_follow_main_arm(&g.lv.hooks, st("bow", 1).unwrap());
}

// player-bow / 玩家的箭 / 射死了掉东西（也掉经验球）
#[test]
fn shot_mobs_drop_experience() {
    let (mut g, mut w) = archer(GameMode::Survival, 5);
    let id = g.mobs.spawn(kind("zombie"), DVec3::new(0.5, 64.0, 5.5), false, false);
    g.mobs.get_mut(id).unwrap().health = 1.0;
    assert!(g.lv.orbs.is_empty() && g.player.xp.total == 0, "前提");
    shoot(&mut g, &mut w, 20);
    for _ in 0..5 {
        if !g.mobs.get(id).expect("刚死，还没消失").alive() {
            break;
        }
        ticks(&mut g, &mut w, 1);
    }
    assert!(!g.mobs.get(id).unwrap().alive(), "前提：射死了");
    // 球可能正往玩家身上飞：地上的加上已经捡到的
    let on_ground: i32 = g.lv.orbs.iter().map(|o| o.value * o.count).sum();
    assert_eq!(on_ground + g.player.xp.total, 5);
}

// 回归：登记写的是全名，物品的名字不带 `minecraft:`，对不上时射出去的箭画成一张朝着相机的图标
#[test]
fn arrows_in_flight_have_their_own_renderer() {
    let (g, _rules) = crate::vanilla_extra::game();
    let own = modapi::client::thrown::ThrownRenderers::of(&g.hooks).expect("登记过");
    for name in ["arrow", "tipped_arrow"] {
        assert!(own.get(crate::potions::stack(name, 1).name()).is_some(), "{name}");
    }
}
