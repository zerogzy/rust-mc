//! 场景测试：枪和飞行物打得到玩家（openspec 变更 guns-hit-players，`specs/multi-player/spec.md` 的那一条需求）。
//! 开枪的甲是 0 号位，站在原点朝 +z；乙后进来。

use game::access::EditWorld;
use game::guns::{GunAct, stack};
use game::{Action, Game, NoHost, Show, Someone};
use glam::DVec3;
use sim::Blocks;
use sim::commands::Me;
use sim::gamerules::Rule;
use sim::item::Stack;
use sim::mob::{Kind, PLAYER};
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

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

/// 甲拿着装了弹的 `gun`，乙在 `far` 格外。返回乙的编号。
fn duel(gun: &str, mode: GameMode, far: f64) -> (Game, Flat, u32) {
    let mut g = Game::new(FEET, GameMode::Survival);
    (g.player.on_ground, g.player.flying, g.spawned) = (true, false, true);
    g.set_me(Me::new("甲", 1));
    let mut s = Stack::named(gun, 1).unwrap_or_else(|| panic!("应有物品 {gun}"));
    if gun != "grenade" {
        stack::change(&mut s, |b| b.load(30));
    }
    g.inv.items[0] = Some(s);
    let mut yi = Someone::new(Me::new("乙", 2), mode);
    yi.player = Player::new(FEET + DVec3::Z * far, mode);
    (yi.player.on_ground, yi.player.flying, yi.spawned) = (true, false, true);
    let yi = g.join(yi);
    let mut w = Flat::default();
    tick(&mut g, &mut w);
    assert_eq!((g.id, health(&g, yi)), (PLAYER, 20.0), "前提：轮到甲，乙满血");
    (g, w, yi)
}

/// 走一刻，返回甲那边发生的事。
fn tick(g: &mut Game, w: &mut Flat) {
    g.tick_all(w, &mut [] as &mut [(u32, NoHost)]);
}

fn health(g: &Game, id: u32) -> f32 {
    g.body_of(id).expect("应在场").vitals.health
}

fn pos(g: &Game, id: u32) -> DVec3 {
    g.body_of(id).expect("应在场").pos
}

fn dead(g: &Game, id: u32) -> Option<String> {
    g.body_of(id).expect("应在场").vitals.dead.clone()
}

fn eye(g: &Game) -> DVec3 {
    g.player.pos + DVec3::Y * g.player.eye_height_target() as f64
}

/// 甲从眼睛朝 `to` 打一发。
fn fire(g: &mut Game, w: &mut Flat, to: DVec3, target: Option<u32>) {
    let eye = eye(g);
    let dir = (to - eye).normalize();
    g.act(Action::Gun(GunAct::Fire { off: false, aiming: true, eye, muzzle: eye + dir, dirs: vec![dir], target, seen: 0.0 }), w);
}

/// 身子中间。
const CHEST: DVec3 = DVec3::new(0.0, 0.9, 0.0);

// multi-player / 枪和飞行物打得到玩家 / 子弹打中玩家
#[test]
fn 子弹打中玩家() {
    let (mut g, mut w, yi) = duel("hk416", GameMode::Survival, 8.0);
    let cow = g.mobs.spawn(Kind::Cow, FEET + DVec3::Z * 11.0, false, false);
    let (full, before) = (g.mobs.get(cow).unwrap().health, pos(&g, yi));
    fire(&mut g, &mut w, before + CHEST, None);
    assert_eq!(health(&g, yi), 15.0, "一发 5 点");
    assert_eq!(g.mobs.get(cow).unwrap().health, full, "乙挡住了，牛没事");
    assert!(g.shows.iter().any(|s| matches!(s, Show::GunHit { at, .. } if (at.z - before.z).abs() < 1.5)), "弹道到乙身上为止：{:?}", g.shows);
    // 紧接着再来一发：不看刚才挨没挨过
    fire(&mut g, &mut w, before + CHEST, None);
    assert_eq!(health(&g, yi), 10.0, "第二发照样 5 点");
    (0..5).for_each(|_| tick(&mut g, &mut w));
    assert!(pos(&g, yi).z - before.z > 0.3, "乙应往后退，从 {before} 到 {}", pos(&g, yi));
    assert_eq!((health(&g, PLAYER), pos(&g, PLAYER)), (20.0, FEET), "甲自己没事");
}

// multi-player / 枪和飞行物打得到玩家 / 爆头
#[test]
fn 爆头() {
    let lost = |up: f64| {
        // 一发 3.5，打头也打不死
        let (mut g, mut w, yi) = duel("mp5", GameMode::Survival, 8.0);
        let to = pos(&g, yi) + DVec3::Y * up;
        fire(&mut g, &mut w, to, None);
        20.0 - health(&g, yi)
    };
    let (body, head) = (lost(0.9), lost(1.6));
    assert!(body > 0.0 && (head / body - 3.0).abs() < 0.01, "打身子 {body}，打头 {head}");
}

// multi-player / 枪和飞行物打得到玩家 / 打死了
#[test]
fn 打死了() {
    let (mut g, mut w, yi) = duel("ak47", GameMode::Survival, 8.0);
    let to = pos(&g, yi) + CHEST;
    (0..4).for_each(|_| fire(&mut g, &mut w, to, None));
    assert_eq!(dead(&g, yi).as_deref(), Some("death.attack.player:@甲"));
    assert!(g.player.alive(), "甲活着");
}

// multi-player / 枪和飞行物打得到玩家 / 规则关着时的枪
#[test]
fn 规则关着时的枪() {
    for on in [true, false] {
        let (mut g, mut w, yi) = duel("ak47", GameMode::Survival, 8.0);
        g.lv.game_rules.set(Rule::PVP, on as i32);
        let to = pos(&g, yi) + CHEST;
        fire(&mut g, &mut w, to, None);
        assert_eq!(health(&g, yi) < 20.0, on, "pvp = {on}，子弹");

        let (mut g, mut w, yi) = duel("smaw", GameMode::Survival, 20.0);
        g.lv.game_rules.set(Rule::PVP, on as i32);
        // 脚边 2 格外的地上
        let to = pos(&g, yi) + DVec3::X * 2.0;
        fire(&mut g, &mut w, to, None);
        (0..60).for_each(|_| tick(&mut g, &mut w));
        assert!(g.arms.missiles.is_empty() && w.0.values().any(|&id| id == AIR), "前提：炸了，地上有坑");
        assert_eq!(health(&g, yi) < 20.0, on, "pvp = {on}，火箭");
    }
}

// multi-player / 枪和飞行物打得到玩家 / 创造和旁观
#[test]
fn 创造和旁观() {
    for (mode, stops) in [(GameMode::Creative, true), (GameMode::Spectator, false)] {
        let (mut g, mut w, yi) = duel("ak47", mode, 8.0);
        let at = FEET + DVec3::Z * 11.0;
        let cow = g.mobs.spawn(Kind::Cow, at, false, false);
        let full = g.mobs.get(cow).unwrap().health;
        fire(&mut g, &mut w, at + DVec3::Y * 0.7, None);
        assert_eq!(health(&g, yi), 20.0, "{mode:?} 不掉血");
        assert_eq!(g.mobs.get(cow).unwrap().health == full, stops, "{mode:?} 挡不挡得住子弹");
    }
}

// multi-player / 枪和飞行物打得到玩家 / 火箭撞上玩家
#[test]
fn 火箭撞上玩家() {
    let (mut g, mut w, yi) = duel("smaw", GameMode::Survival, 25.0);
    // 比眼睛还高一点，不撞上他的话一路飞过去
    let to = pos(&g, yi) + DVec3::Y * 1.7;
    fire(&mut g, &mut w, to, None);
    assert_eq!(g.arms.missiles.len(), 1, "前提：打出去了");
    let mut n = 0;
    while !g.arms.missiles.is_empty() && n < 40 {
        tick(&mut g, &mut w);
        n += 1;
    }
    tick(&mut g, &mut w);
    assert!(n < 40, "应在乙身上炸开");
    assert_eq!(dead(&g, yi).as_deref(), Some("death.attack.explosion.player:@甲"));
    assert_eq!(health(&g, PLAYER), 20.0, "甲离得远，没事");
}

// multi-player / 枪和飞行物打得到玩家 / 手雷砸到玩家
#[test]
fn 手雷砸到玩家() {
    let (mut g, mut w, yi) = duel("grenade", GameMode::Survival, 4.0);
    let eye = eye(&g);
    let dir = (pos(&g, yi) + CHEST - eye).normalize();
    g.act(Action::Gun(GunAct::Throw { eye, dir }), &mut w);
    let (mut n, mut far) = (0, 0f64);
    while health(&g, yi) == 20.0 && n < 20 {
        tick(&mut g, &mut w);
        far = far.max(g.arms.missiles.first().expect("还没到时间，不该炸").pos[1].z);
        n += 1;
    }
    assert_eq!(health(&g, yi), 19.5, "砸一下半点血");
    assert!(far < pos(&g, yi).z + 0.5, "应弹开，不穿过去：{far}");
    // 5 秒到了才炸
    (n..95).for_each(|_| tick(&mut g, &mut w));
    assert_eq!(g.arms.missiles.len(), 1, "还没到时间");
    (0..10).for_each(|_| tick(&mut g, &mut w));
    assert!(g.arms.missiles.is_empty(), "到时间炸了");
}

// multi-player / 枪和飞行物打得到玩家 / 锁定玩家
#[test]
fn 锁定玩家() {
    let (mut g, mut w, yi) = duel("javelin", GameMode::Survival, 80.0);
    let from = pos(&g, yi);
    fire(&mut g, &mut w, from + CHEST, Some(yi));
    assert_eq!(g.arms.missiles.len(), 1, "锁住玩家也打得出去");
    // 飞起来以后乙横着跑开 12 格
    (0..15).for_each(|_| tick(&mut g, &mut w));
    g.as_player(yi, |g| g.player.pos.x += 12.0).expect("乙应在场");
    let mut n = 0;
    while !g.arms.missiles.is_empty() && n < 400 {
        tick(&mut g, &mut w);
        n += 1;
    }
    tick(&mut g, &mut w);
    assert!(n > 0 && n < 400, "前提：跑开以后才落地，落了：{n}");
    let holes: Vec<_> = w.0.iter().filter(|(_, id)| **id == AIR).map(|(p, _)| p[0] as f64).collect();
    let mid = holes.iter().sum::<f64>() / holes.len().max(1) as f64;
    assert!((mid - (from.x + 12.0)).abs() < 4.0, "坑应在乙现在的位置，x = {mid}");
    assert!(dead(&g, yi).is_some_and(|d| d.ends_with(":@甲")), "炸死了：{:?}", dead(&g, yi));
}
