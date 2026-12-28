//! 场景测试：枪和飞行物打得到玩家（openspec 变更 guns-hit-players，`specs/pointblank/spec.md` 的那一条需求）。
//! 开枪的甲是 0 号位，站在原点朝 +z；乙后进来。

use crate::testkit::{FEET, Rig, own};
use game::{NoHost, Someone};
use glam::DVec3;
use pointblank::net::{Ask, Tell};
use pointblank::stack;
use sim::commands::Me;
use sim::gamerules::Rule;
use sim::mob::{Kind, PLAYER};
use sim::player::{GameMode, Player};
use world::AIR;

/// 甲拿着装了弹的 `gun`，乙在 `far` 格外。返回乙的编号。
fn duel(gun: &str, mode: GameMode, far: f64) -> (Rig, u32) {
    let mut r = Rig::new(GameMode::Survival);
    r.g.set_me(Me::new("甲", 1));
    let mut s = own(gun).expect("应有这把枪");
    if gun != "grenade" {
        stack::change(&mut s, |b| b.load(30));
    }
    r.g.inv.items[0] = Some(s);
    let mut yi = Someone::new(Me::new("乙", 2), mode);
    yi.player = Player::new(FEET + DVec3::Z * far, mode);
    (yi.player.on_ground, yi.player.flying, yi.spawned) = (true, false, true);
    let yi = r.g.join(yi);
    tick(&mut r);
    assert_eq!((r.g.id, health(&r, yi)), (PLAYER, 20.0), "前提：轮到甲，乙满血");
    (r, yi)
}

/// 走一刻，返回服务端说的。
fn step(r: &mut Rig) -> Vec<Tell> {
    r.g.tick_all(&mut r.w, &mut [] as &mut [(u32, NoHost)]);
    r.tells().into_iter().map(|t| t.1).collect()
}

fn tick(r: &mut Rig) {
    step(r);
}

fn health(r: &Rig, id: u32) -> f32 {
    r.g.body_of(id).expect("应在场").vitals.health
}

fn pos(r: &Rig, id: u32) -> DVec3 {
    r.g.body_of(id).expect("应在场").pos
}

fn dead(r: &Rig, id: u32) -> Option<String> {
    r.g.body_of(id).expect("应在场").vitals.dead.clone()
}

fn eye(r: &Rig) -> DVec3 {
    r.g.player.pos + DVec3::Y * r.g.player.eye_height_target() as f64
}

/// 飞着几个。
fn flying(r: &Rig) -> usize {
    r.g.lv.attachments.get(r.host.arms).map_or(0, |a| a.flying())
}

/// 甲从眼睛朝 `to` 打一发。
fn fire(r: &mut Rig, to: DVec3, target: Option<u32>) -> Vec<Tell> {
    let eye = eye(r);
    let dir = (to - eye).normalize();
    r.send(Ask::Fire { off: false, aiming: true, eye: eye.into(), muzzle: (eye + dir).into(), dirs: vec![dir.into()], target, seen: 0.0 })
}

/// 身子中间。
const CHEST: DVec3 = DVec3::new(0.0, 0.9, 0.0);

// pointblank / 枪和飞行物打得到玩家 / 子弹打中玩家
#[test]
fn 子弹打中玩家() {
    let (mut r, yi) = duel("hk416", GameMode::Survival, 8.0);
    let cow = r.g.mobs.spawn(Kind::Cow, FEET + DVec3::Z * 11.0, false, false);
    let (full, before) = (r.g.mobs.get(cow).unwrap().health, pos(&r, yi));
    let told = fire(&mut r, before + CHEST, None);
    assert_eq!(health(&r, yi), 15.0, "一发 5 点");
    assert_eq!(r.g.mobs.get(cow).unwrap().health, full, "乙挡住了，牛没事");
    assert!(told.iter().any(|s| matches!(s, Tell::Hit { at, .. } if (at[2] - before.z).abs() < 1.5)), "弹道到乙身上为止：{told:?}");
    // 紧接着再来一发：不看刚才挨没挨过
    fire(&mut r, before + CHEST, None);
    assert_eq!(health(&r, yi), 10.0, "第二发照样 5 点");
    (0..5).for_each(|_| tick(&mut r));
    assert!(pos(&r, yi).z - before.z > 0.3, "乙应往后退，从 {before} 到 {}", pos(&r, yi));
    assert_eq!((health(&r, PLAYER), pos(&r, PLAYER)), (20.0, FEET), "甲自己没事");
}

// pointblank / 枪和飞行物打得到玩家 / 爆头
#[test]
fn 爆头() {
    let lost = |up: f64| {
        // 一发 3.5，打头也打不死
        let (mut r, yi) = duel("mp5", GameMode::Survival, 8.0);
        let to = pos(&r, yi) + DVec3::Y * up;
        fire(&mut r, to, None);
        20.0 - health(&r, yi)
    };
    let (body, head) = (lost(0.9), lost(1.6));
    assert!(body > 0.0 && (head / body - 3.0).abs() < 0.01, "打身子 {body}，打头 {head}");
}

// pointblank / 枪和飞行物打得到玩家 / 打死了
#[test]
fn 打死了() {
    let (mut r, yi) = duel("ak47", GameMode::Survival, 8.0);
    let to = pos(&r, yi) + CHEST;
    (0..4).for_each(|_| _ = fire(&mut r, to, None));
    assert_eq!(dead(&r, yi).as_deref(), Some("death.attack.player:@甲"));
    assert!(r.g.player.alive(), "甲活着");
}

// pointblank / 枪和飞行物打得到玩家 / 规则关着时的枪
#[test]
fn 规则关着时的枪() {
    for on in [true, false] {
        let (mut r, yi) = duel("ak47", GameMode::Survival, 8.0);
        r.g.lv.game_rules.set(Rule::PVP, on as i32);
        let to = pos(&r, yi) + CHEST;
        fire(&mut r, to, None);
        assert_eq!(health(&r, yi) < 20.0, on, "pvp = {on}，子弹");
        // 同一时间只能开一局
        drop(r);

        let (mut r, yi) = duel("smaw", GameMode::Survival, 20.0);
        r.g.lv.game_rules.set(Rule::PVP, on as i32);
        // 脚边 2 格外的地上
        let to = pos(&r, yi) + DVec3::X * 2.0;
        fire(&mut r, to, None);
        (0..60).for_each(|_| tick(&mut r));
        assert!(flying(&r) == 0 && r.w.0.values().any(|&id| id == AIR), "前提：炸了，地上有坑");
        assert_eq!(health(&r, yi) < 20.0, on, "pvp = {on}，火箭");
    }
}

// pointblank / 枪和飞行物打得到玩家 / 创造和旁观
#[test]
fn 创造和旁观() {
    for (mode, stops) in [(GameMode::Creative, true), (GameMode::Spectator, false)] {
        let (mut r, yi) = duel("ak47", mode, 8.0);
        let at = FEET + DVec3::Z * 11.0;
        let cow = r.g.mobs.spawn(Kind::Cow, at, false, false);
        let full = r.g.mobs.get(cow).unwrap().health;
        fire(&mut r, at + DVec3::Y * 0.7, None);
        assert_eq!(health(&r, yi), 20.0, "{mode:?} 不掉血");
        assert_eq!(r.g.mobs.get(cow).unwrap().health == full, stops, "{mode:?} 挡不挡得住子弹");
    }
}

// pointblank / 枪和飞行物打得到玩家 / 火箭撞上玩家
#[test]
fn 火箭撞上玩家() {
    let (mut r, yi) = duel("smaw", GameMode::Survival, 25.0);
    // 比眼睛还高一点，不撞上他的话一路飞过去
    let to = pos(&r, yi) + DVec3::Y * 1.7;
    fire(&mut r, to, None);
    assert_eq!(flying(&r), 1, "前提：打出去了");
    let mut n = 0;
    while flying(&r) > 0 && n < 40 {
        tick(&mut r);
        n += 1;
    }
    tick(&mut r);
    assert!(n < 40, "应在乙身上炸开");
    assert_eq!(dead(&r, yi).as_deref(), Some("death.attack.explosion.player:@甲"));
    assert_eq!(health(&r, PLAYER), 20.0, "甲离得远，没事");
}

// pointblank / 枪和飞行物打得到玩家 / 手雷砸到玩家
#[test]
fn 手雷砸到玩家() {
    let (mut r, yi) = duel("grenade", GameMode::Survival, 4.0);
    let eye = eye(&r);
    let dir = (pos(&r, yi) + CHEST - eye).normalize();
    r.send(Ask::Throw { eye: eye.into(), dir: dir.into() });
    let (mut n, mut far) = (0, 0f64);
    while health(&r, yi) == 20.0 && n < 20 {
        let told = step(&mut r);
        let at = told.iter().find_map(|t| if let Tell::Flying(l) = t { l.first().map(|m| m.pos[1][2]) } else { None });
        far = far.max(at.expect("还没到时间，不该炸"));
        n += 1;
    }
    assert_eq!(health(&r, yi), 19.5, "砸一下半点血");
    assert!(far < pos(&r, yi).z + 0.5, "应弹开，不穿过去：{far}");
    // 5 秒到了才炸
    (n..95).for_each(|_| tick(&mut r));
    assert_eq!(flying(&r), 1, "还没到时间");
    (0..10).for_each(|_| tick(&mut r));
    assert!(flying(&r) == 0, "到时间炸了");
}

// pointblank / 枪和飞行物打得到玩家 / 锁定玩家
#[test]
fn 锁定玩家() {
    let (mut r, yi) = duel("javelin", GameMode::Survival, 80.0);
    let from = pos(&r, yi);
    fire(&mut r, from + CHEST, Some(yi));
    assert_eq!(flying(&r), 1, "锁住玩家也打得出去");
    // 飞起来以后乙横着跑开 12 格
    (0..15).for_each(|_| tick(&mut r));
    r.g.as_player(yi, |g| g.player.pos.x += 12.0).expect("乙应在场");
    let mut n = 0;
    while flying(&r) > 0 && n < 400 {
        tick(&mut r);
        n += 1;
    }
    tick(&mut r);
    assert!(n > 0 && n < 400, "前提：跑开以后才落地，落了：{n}");
    let holes: Vec<_> = r.w.0.iter().filter(|(_, id)| **id == AIR).map(|(p, _)| p[0] as f64).collect();
    let mid = holes.iter().sum::<f64>() / holes.len().max(1) as f64;
    assert!((mid - (from.x + 12.0)).abs() < 4.0, "坑应在乙现在的位置，x = {mid}");
    assert!(dead(&r, yi).is_some_and(|d| d.ends_with(":@甲")), "炸死了：{:?}", dead(&r, yi));
}
