//! 场景测试：同一个 `Game` 里几个玩家一起玩，只用权威 crate（openspec 变更 multi-player，`specs/multi-player/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。区块那一条需求在 `crates/world/tests/scenario/multi_player.rs`。
//! 走刻都用 `Game::tick_all`，没有宿主：输入由测试直接交动作。甲是 0 号位的 `PLAYER`，乙、丙、丁后进来。

use game::access::{EditWorld, Sight, edit};
use game::body::Seat;
use game::interact::Event;
use game::menu::{ContainerInput, SlotRef};
use game::{Action, Game, NoHost, Out, PlayerAct, Pointed, Round, Someone};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::commands::{Me, Turn};
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::item::{Slot, Stack};
use sim::level::{BlockEntity, kind};
use sim::mob::{Kind, PLAYER};
use sim::player::{GameMode, Keys, Player};
use sim::uses::{Arg, Menu};
use std::collections::{BTreeMap, HashMap, HashSet};
use world::{AIR, BlockId, STONE, reg};

// ---------------- 世界和人 ----------------

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat {
    cells: HashMap<[i32; 3], BlockId>,
    /// 地面那一层（y = 63）铺着草，动物会自然生成；平时整个是石头，不会。
    grass: Option<BlockId>,
}

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        let ground = || match y {
            63 => self.grass.unwrap_or(STONE),
            y if y < 63 => STONE,
            _ => AIR,
        };
        self.cells.get(&[x, y, z]).copied().unwrap_or_else(ground)
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.cells.extend(list.iter().copied());
        !list.is_empty()
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        (0..80).rev().find(|&y| self.block(x, y, z) != AIR).map_or(0, |y| y + 1)
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

/// 甲一个人，生存模式，站在 `pos` 的地上。
fn game_at(pos: DVec3) -> Game {
    let mut g = Game::new(pos, GameMode::Survival);
    g.player.on_ground = true;
    g.spawned = true;
    g.inv = Default::default();
    g.set_me(Me::new("甲", 1));
    g
}

/// 要进来的一个人，已经落了脚。
fn person(name: &str, uuid: u128, pos: DVec3, mode: GameMode) -> Someone {
    let mut s = Someone::new(Me::new(name, uuid), mode);
    s.player = Player::new(pos, mode);
    s.player.on_ground = true;
    s.spawned = true;
    s
}

fn join(g: &mut Game, name: &str, uuid: u128, pos: DVec3) -> u32 {
    g.join(person(name, uuid, pos, GameMode::Survival))
}

/// 所有人一起走一刻。
fn tick(g: &mut Game, w: &mut Flat) -> Round {
    g.tick_all(w, &mut [] as &mut [(u32, NoHost)])
}

fn ticks(g: &mut Game, w: &mut Flat, n: u32) {
    for _ in 0..n {
        tick(g, w);
    }
}

/// 换到这个人身上做点什么；他得在场。
fn on<R>(g: &mut Game, id: u32, f: impl FnOnce(&mut Game) -> R) -> R {
    g.as_player(id, f).unwrap_or_else(|| panic!("{id} 应在场"))
}

fn pos(g: &Game, id: u32) -> DVec3 {
    g.body_of(id).unwrap_or_else(|| panic!("{id} 应在场")).pos
}

fn health(g: &Game, id: u32) -> f32 {
    g.body_of(id).unwrap_or_else(|| panic!("{id} 应在场")).vitals.health
}

fn input(keys: Keys) -> Action {
    Action::PlayerInput { keys, aim: None, shift: keys.shift, look: None }
}

/// 这个人物品栏、副手、鼠标上一共有几个 `name`。
fn has(g: &mut Game, id: u32, name: &str) -> u32 {
    on(g, id, |g| g.inv.items.iter().chain([&g.inv.offhand, &g.inv.carried]).flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum())
}

/// 一个静止的掉落物，马上就能捡。
fn drop_at(g: &mut Game, at: DVec3, name: &str, n: u8) {
    g.drops.spawn_item(at, DVec3::ZERO, st(name, n).unwrap(), 0);
}

// ---------------- 一局里有几个玩家 ----------------

// multi-player / 一局里有几个玩家 / 进来和离开
#[test]
fn 进来和离开() {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    g.inv.items[0] = st("stone", 5);
    let mut b = person("乙", 2, DVec3::new(10.5, 64.0, 0.5), GameMode::Survival);
    b.inv.items[0] = st("diamond", 3);
    b.spawn = Some((IVec3::new(10, 64, 0), 0.0));
    let yi = g.join(b);
    let bing = join(&mut g, "丙", 3, DVec3::new(20.5, 64.0, 0.5));
    tick(&mut g, &mut w);
    assert_eq!(g.ids().first(), Some(&PLAYER), "甲的编号是 PLAYER");
    assert_eq!(g.ids().iter().copied().collect::<HashSet<_>>(), HashSet::from([PLAYER, yi, bing]));
    assert_eq!(g.crowd(), 3, "三个人的编号互不相同");
    assert_eq!(has(&mut g, yi, "diamond"), 3, "前提：乙带着钻石");

    let gone = g.leave(yi).expect("乙应在场");
    assert_eq!((gone.me.name.as_str(), gone.inv.items[0].clone()), ("乙", st("diamond", 3)), "走的时候交回乙自己的东西");
    assert!(g.body_of(yi).is_none(), "乙走了");
    tick(&mut g, &mut w);

    let ding = join(&mut g, "丁", 4, DVec3::new(30.5, 64.0, 0.5));
    assert_eq!(ding, yi, "丁用乙用过的编号");
    tick(&mut g, &mut w);
    assert_eq!(g.ids().iter().copied().collect::<HashSet<_>>(), HashSet::from([PLAYER, ding, bing]));
    let d = on(&mut g, ding, |g| (g.cmd.me.name.clone(), g.inv.items.iter().flatten().count(), g.spawn, g.player.pos.x));
    assert_eq!(d, ("丁".to_string(), 0, None, 30.5), "丁是新来的，身上没有乙的东西");
    assert_eq!((has(&mut g, PLAYER, "stone"), has(&mut g, PLAYER, "diamond"), has(&mut g, bing, "diamond")), (5, 0, 0), "别人的东西没动");
    assert_eq!((pos(&g, PLAYER), pos(&g, bing).x), (FEET, 20.5));
}

// multi-player / 一局里有几个玩家 / 各走各的
#[test]
fn 各走各的() {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    let at = DVec3::new(8.5, 64.0, 0.5);
    let yi = join(&mut g, "乙", 2, at);
    drop_at(&mut g, FEET + DVec3::Z * 2.5, "stone", 3);
    g.act(input(Keys { forward: true, ..Default::default() }), &mut w);
    ticks(&mut g, &mut w, 20);
    let a = pos(&g, PLAYER);
    assert!(a.z - FEET.z > 2.0 && (a.x - FEET.x).abs() < 1e-6, "甲应往前（+z）走了，在 {a}");
    assert!(pos(&g, yi).distance(at) < 1e-6, "乙应在原地，在 {}", pos(&g, yi));
    assert_eq!(has(&mut g, PLAYER, "stone"), 3, "甲路过捡起来");
    assert_eq!(on(&mut g, yi, |g| g.inv.items.iter().flatten().count()), 0, "乙那里没有");
}

/// 一刻走完以后甲和世界的样子。
#[derive(Debug, PartialEq)]
struct Shot {
    pos: DVec3,
    health: f32,
    bag: Vec<(usize, Stack)>,
    blocks: BTreeMap<[i32; 3], BlockId>,
    /// 编号、种类、位置、朝向、血量。
    mobs: Vec<(u32, Kind, DVec3, f32, f32)>,
}

fn shot(g: &mut Game, w: &Flat) -> Shot {
    on(g, PLAYER, |g| Shot {
        pos: g.player.pos,
        health: g.player.vitals.health,
        bag: g.inv.items.iter().enumerate().filter_map(|(i, s)| s.clone().map(|s| (i, s))).collect(),
        blocks: w.cells.iter().map(|(k, v)| (*k, *v)).collect(),
        mobs: g.mobs.list.iter().map(|m| (m.id, m.kind, m.pos, m.yaw, m.health)).collect(),
    })
}

/// 甲在第 `n` 刻之前做的事：落地、打一下羊、往前走着捡东西、挖一格、掉头跳着走远、再挖一格。
fn script(g: &mut Game, w: &mut Flat, n: u32, sheep: u32) {
    let walk = |jump| input(Keys { forward: true, jump, ..Default::default() });
    let dig = |g: &Game, action| Action::PlayerAction { action, pos: g.player.pos.floor().as_ivec3() + IVec3::new(0, -1, 1), direction: IVec3::Y };
    let a = match n {
        25 => Action::Attack { entity: Pointed::Mob(sheep) },
        30 => walk(false),
        70 | 270 => input(Keys::default()),
        80 | 280 => dig(g, PlayerAct::StartDestroyBlock),
        110 | 310 => dig(g, PlayerAct::AbortDestroyBlock),
        120 => {
            g.player.y_rot = 180.0;
            walk(true)
        }
        320 => {
            g.player.y_rot = 90.0;
            walk(false)
        }
        _ => return,
    };
    g.act(a, w);
}

/// 两局同样的世界，后一局多一个一直跟在甲身边的旁观者，甲做同样的事走 400 刻，逐刻比。`grass` = 地上有草，动物会自然生成。
fn same_with_watcher(grass: bool) {
    let start = || {
        let w = Flat { grass: grass.then(|| world::id_of("grass_block").expect("应有草方块")), ..Default::default() };
        // 从 6 格高落下来，血量会动
        let mut g = game_at(FEET + DVec3::Y * 6.0);
        g.player.on_ground = false;
        g.inv.items[0] = st("iron_pickaxe", 1);
        drop_at(&mut g, FEET + DVec3::Z * 4.0, "stone", 7);
        let mut ids = Vec::new();
        for (kind, x, z) in [(Kind::Sheep, 3.0, 2.0), (Kind::Cow, -4.0, 3.0), (Kind::Pig, 5.0, -4.0), (Kind::Chicken, -3.0, -5.0)] {
            ids.push(g.mobs.spawn(kind, FEET + DVec3::new(x, 0.0, z), false, false));
        }
        (g, w, ids)
    };
    let ((mut a, mut wa, ids), (mut b, mut wb, ids_b)) = (start(), start());
    assert_eq!(ids, ids_b, "前提：两局的动物编号一样");
    let watcher = b.join(person("乙", 2, b.player.pos, GameMode::Spectator));

    let first = shot(&mut a, &wa);
    assert_eq!(first, shot(&mut b, &wb), "前提：两局开头一样");
    let (mut lowest, mut farthest) = (20.0f32, 0.0f64);
    for n in 0..400 {
        script(&mut a, &mut wa, n, ids[0]);
        script(&mut b, &mut wb, n, ids[0]);
        let beside = b.player.pos;
        on(&mut b, watcher, |g| (g.player.pos, g.player.old_pos) = (beside, beside));
        tick(&mut a, &mut wa);
        tick(&mut b, &mut wb);
        let (one, two) = (shot(&mut a, &wa), shot(&mut b, &wb));
        assert_eq!(one.pos, two.pos, "第 {n} 刻：甲的位置");
        assert_eq!(one.health, two.health, "第 {n} 刻：甲的血量");
        assert_eq!(one.bag, two.bag, "第 {n} 刻：甲的物品栏");
        assert_eq!(one.blocks, two.blocks, "第 {n} 刻：方块");
        assert_eq!(one.mobs.len(), two.mobs.len(), "第 {n} 刻：动物有几只");
        for (x, y) in one.mobs.iter().zip(&two.mobs) {
            assert_eq!(x, y, "第 {n} 刻：动物（编号、种类、位置、朝向、血量）；它离甲 {:.1} 格", x.2.distance(one.pos));
        }
        (lowest, farthest) = (lowest.min(one.health), farthest.max(one.pos.distance(FEET)));
    }
    // 前提：这 400 刻里真的有事发生，不是两局都没动
    let last = shot(&mut a, &wa);
    assert!(lowest < 20.0, "前提：甲摔疼过");
    assert!(farthest > 15.0, "前提：甲走远过，最远 {farthest}");
    assert!(last.bag.iter().any(|(_, s)| s.name() == "stone"), "前提：甲捡到了石头，身上是 {:?}", last.bag);
    assert!(last.blocks.values().any(|&id| id == AIR), "前提：甲挖掉了方块");
    assert!(first.mobs.iter().any(|m| last.mobs.iter().any(|l| l.0 == m.0 && l.2.distance(m.2) > 1.0)), "前提：有动物走动过");
    if grass {
        assert!(last.mobs.len() > first.mobs.len(), "前提：有动物自然生成");
    }
    assert!(pos(&b, watcher).distance(last.pos) < 2.0, "前提：旁观者跟着甲，在 {}", pos(&b, watcher));
}

// multi-player / 一局里有几个玩家 / 旁观者身边的动物照样动
#[test]
fn 旁观者身边的动物照样动() {
    let grass = Some(world::id_of("grass_block").expect("应有草方块"));
    let (mut g, mut w) = (game_at(FEET), Flat { grass, ..Default::default() });
    let far = FEET + DVec3::X * 1000.0;
    let watcher = g.join(person("乙", 2, far, GameMode::Spectator));
    let at = far + DVec3::X * 5.0;
    let cow = g.mobs.spawn(Kind::Cow, at, false, false);
    let mut moved = false;
    for n in 0..400 {
        tick(&mut g, &mut w);
        let m = g.mobs.get(cow).unwrap_or_else(|| panic!("第 {n} 刻：牛不见了"));
        moved |= m.pos.distance(at) > 0.5;
    }
    assert!(pos(&g, watcher).distance(far) < 1e-6, "前提：旁观者没动");
    assert!(moved, "牛应走动过，没有冻住");
    assert!(g.mobs.list.iter().any(|m| m.pos.distance(FEET) < 200.0), "前提：甲周围生成了动物");
    let near: Vec<_> = g.mobs.list.iter().filter(|m| m.id != cow && m.pos.distance(far) < 300.0).map(|m| (m.kind, m.pos)).collect();
    assert!(near.is_empty(), "旁观者周围不该多出动物：{near:?}");
}

// multi-player / 一局里有几个玩家 / 一个人时不变
#[test]
fn 一个人时不变() {
    same_with_watcher(false);
}

// multi-player / 一局里有几个玩家 / 一个人时不变（动物会自然生成的世界）
#[test]
fn 一个人时不变_自然生成的动物() {
    same_with_watcher(true);
}

// multi-player / 一局里有几个玩家（一只坐骑、一把椅子只坐一个人，Entity.canAddPassenger）
#[test]
fn 坐骑和椅子只坐一个人() {
    let (mut g, w) = (game_at(FEET), Flat::default());
    let yi = join(&mut g, "乙", 2, FEET + DVec3::X);
    let pig = g.mobs.spawn(Kind::Pig, FEET, false, false);
    g.hands_event(&Event::Ride(pig), &w);
    assert_eq!(g.ride, Some(pig), "前提：甲骑上了");
    on(&mut g, yi, |g| g.hands_event(&Event::Ride(pig), &w));
    assert_eq!(on(&mut g, yi, |g| g.ride), None, "乙上不去");
    let chair = |x: i32| Seat { pos: IVec3::new(x, 64, 0), at: FEET + DVec3::X * x as f64, yaw: None, entity: None };
    g.hands_event(&Event::Sit(chair(3)), &w);
    assert!(g.seat.is_some() && g.ride.is_none(), "前提：甲坐下了");
    on(&mut g, yi, |g| g.hands_event(&Event::Sit(chair(3)), &w));
    assert!(on(&mut g, yi, |g| g.seat).is_none(), "同一把坐不下");
    on(&mut g, yi, |g| g.hands_event(&Event::Sit(chair(4)), &w));
    assert!(on(&mut g, yi, |g| g.seat).is_some(), "旁边那把可以");
    on(&mut g, yi, |g| g.hands_event(&Event::Ride(pig), &w));
    assert_eq!(on(&mut g, yi, |g| g.ride), Some(pig), "甲下来以后猪可以骑");
}

// ---------------- 一刻里世界只走一遍 ----------------

// multi-player / 一刻里世界只走一遍 / 时间不因人多变快
#[test]
fn 时间不因人多变快() {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    join(&mut g, "乙", 2, DVec3::new(5.5, 64.0, 0.5));
    join(&mut g, "丙", 3, DVec3::new(-5.5, 64.0, 0.5));
    assert_eq!(g.crowd(), 3, "前提：三个人");
    // 离谁都远，捡不到
    drop_at(&mut g, DVec3::new(0.5, 64.0, 20.5), "stone", 1);
    let (time, level, age) = (g.time.now(), g.lv.time, g.drops.list[0].age);
    ticks(&mut g, &mut w, 100);
    assert_eq!(g.time.now() - time, 100.0, "世界时间");
    assert_eq!(g.lv.time - level, 100, "方块的刻数");
    assert_eq!(g.drops.list.len(), 1, "前提：石头还在地上");
    assert_eq!(g.drops.list[0].age - age, 100, "石头的年龄");
}

// multi-player / 一刻里世界只走一遍 / 一件东西一个人捡
#[test]
fn 一件东西一个人捡() {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    let yi = join(&mut g, "乙", 2, FEET);
    drop_at(&mut g, FEET, "stone", 10);
    ticks(&mut g, &mut w, 10);
    let got = (has(&mut g, PLAYER, "stone"), has(&mut g, yi, "stone"));
    assert_eq!(got.0 + got.1, 10, "两个人一共多了 10 个，各有 {got:?}");
    assert!(got.0 == 0 || got.1 == 0, "同一个掉落物只归一个人，各有 {got:?}");
    assert!(g.drops.list.is_empty(), "地上没有了");
}

// multi-player / 一刻里世界只走一遍 / 两个人开同一个箱子
#[test]
fn 两个人开同一个箱子() {
    let at = IVec3::new(0, 64, 2);
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    let yi = join(&mut g, "乙", 2, FEET + DVec3::X);
    let id = world::id_of("chest").expect("应有箱子");
    w.apply(&[(at.to_array(), id)]);
    let mut items = vec![None; sim::level::slot_count(id)];
    items[0] = st("stone", 10);
    g.lv.restore(at, kind(id), BlockEntity { items, ..Default::default() });
    for who in [PLAYER, yi] {
        on(&mut g, who, |g| g.open_menu(Menu::Chest(at, None), id, &mut w));
    }
    tick(&mut g, &mut w);
    for who in [PLAYER, yi] {
        assert_eq!(on(&mut g, who, |g| g.menu.menu), Some(Menu::Chest(at, None)), "前提：两个人都开着箱子");
    }
    assert_eq!(g.lv.entities[&at].items[0], st("stone", 10), "前提：箱子里有一组");

    let click = |g: &mut Game, w: &mut Flat| {
        let slot_num = g.menu.slots.iter().position(|&s| s == SlotRef::Box(0)).expect("箱子第 0 格") as i16;
        g.act(Action::ContainerClick { container_id: g.menu.id, slot_num, button_num: 0, input: ContainerInput::Pickup }, w);
        g.inv.carried.clone()
    };
    assert_eq!(on(&mut g, PLAYER, |g| click(g, &mut w)), st("stone", 10), "甲拿起来");
    assert_eq!(on(&mut g, yi, |g| click(g, &mut w)), None, "乙再点那一格，什么也没拿到");
    tick(&mut g, &mut w);
    assert_eq!((has(&mut g, PLAYER, "stone"), has(&mut g, yi, "stone")), (10, 0));
    assert!(g.lv.entities[&at].items.iter().all(Option::is_none), "箱子空了");
}

// ---------------- 世界里的事算在对的人头上 ----------------

// multi-player / 世界里的事算在对的人头上 / 炸到近的那个
#[test]
fn 炸到近的那个() {
    let far = FEET + DVec3::X * 60.0;
    // 近的是甲；再换过来，近的是乙
    for swap in [false, true] {
        let mut w = Flat::default();
        let mut g = game_at(if swap { far } else { FEET });
        let yi = join(&mut g, "乙", 2, if swap { FEET } else { far });
        let (near, away) = if swap { (yi, PLAYER) } else { (PLAYER, yi) };
        let cow = g.mobs.spawn(Kind::Cow, FEET + DVec3::X * 4.0, false, false);
        // 先走一刻，世界记下大家在哪
        tick(&mut g, &mut w);
        let (full, still, at) = (g.mobs.get(cow).unwrap().health, pos(&g, away), pos(&g, near));
        // 正在两个中间，离地一格
        edit(&mut w, &mut g.lv, |e| e.explode(FEET + DVec3::new(2.0, 1.0, 0.0), 2.0));
        tick(&mut g, &mut w);
        assert!(health(&g, near) < 20.0, "swap = {swap}：跟前的人应掉血");
        let m = g.mobs.get(cow).expect("牛应还在");
        assert!(m.health < full, "swap = {swap}：牛应掉血，还是 {}", m.health);
        assert!(m.vel.x > 0.05, "swap = {swap}：牛应往外飞，速度 {}", m.vel);
        ticks(&mut g, &mut w, 3);
        assert!(at.x - pos(&g, near).x > 0.1, "swap = {swap}：跟前的人应被炸飞，从 {at} 到 {}", pos(&g, near));
        assert_eq!(health(&g, away), 20.0, "swap = {swap}：60 格外的人不掉血");
        assert!(pos(&g, away).distance(still) < 1e-6, "swap = {swap}：60 格外的人不动");
    }
}

// multi-player / 世界里的事算在对的人头上 / 铁砧砸到第二个人
#[test]
fn 铁砧砸到第二个人() {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    let yi = join(&mut g, "乙", 2, FEET + DVec3::X * 5.0);
    let o = g.execute("setblock 5 70 0 anvil", PermissionLevel::Gamemasters, &mut w);
    assert!(o.error.is_none(), "{:?}", o.error);
    let is_anvil = |w: &Flat, y| kind(w.block(5, y, 0)) == sim::level::Kind::Anvil;
    assert!(is_anvil(&w, 70), "前提：铁砧在乙头顶上");
    let mut n = 0;
    while health(&g, yi) == 20.0 && n < 60 {
        tick(&mut g, &mut w);
        n += 1;
    }
    assert!(!is_anvil(&w, 70), "前提：铁砧掉下来了");
    assert!(health(&g, yi) < 20.0, "乙应被砸到（等了 {n} 刻）");
    assert_eq!(health(&g, PLAYER), 20.0, "甲在旁边 5 格，不掉血");
    ticks(&mut g, &mut w, 5);
    assert_eq!(health(&g, PLAYER), 20.0, "之后也不掉");
}

// multi-player / 世界里的事算在对的人头上 / 被狼咬的是乙
#[test]
fn 被狼咬的是乙() {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    let yi = join(&mut g, "乙", 2, FEET + DVec3::X * 40.0);
    let wolf = g.mobs.spawn(Kind::Wolf, FEET + DVec3::X * 43.0, false, false);
    // 没驯服的狼挨了打才还手
    let i = g.mobs.find(wolf).unwrap();
    assert!(g.mobs.hurt(&Sight(&w), i, 1.0, yi, None, 0.0), "前提：乙打中了狼");
    let (mut n, mut before, mut from) = (0, DVec3::ZERO, DVec3::ZERO);
    while health(&g, yi) == 20.0 && n < 400 {
        (before, from) = (pos(&g, yi), g.mobs.get(wolf).expect("狼应还在").pos);
        tick(&mut g, &mut w);
        n += 1;
    }
    assert!(health(&g, yi) < 20.0, "前提：野狼应在 400 刻里打中乙，它在 {}", g.mobs.get(wolf).unwrap().pos);
    assert_eq!(g.mobs.get(wolf).unwrap().target, yi, "狼盯着的是乙");
    ticks(&mut g, &mut w, 3);
    let away = (before - from).with_y(0.0).normalize();
    let moved = (pos(&g, yi) - before).dot(away);
    assert!(moved > 0.3, "乙应往后退，只退了 {moved}");
    assert_eq!(health(&g, PLAYER), 20.0, "甲不掉血");
    assert!(pos(&g, PLAYER).distance(FEET) < 1e-6, "甲不动，在 {}", pos(&g, PLAYER));
}

/// 换到这个人身上执行一行命令，得成功；返回命令的结果。
fn run(g: &mut Game, w: &mut Flat, id: u32, line: &str) -> i32 {
    let o = on(g, id, |g| g.execute(line, sim::hooks::command::PermissionLevel::Gamemasters, w));
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    o.results[0].1
}

// multi-player / 世界里的事算在对的人头上 / 附身和坐骑
#[test]
fn 附身和坐骑各是各的() {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    let yi = join(&mut g, "乙", 2, FEET + DVec3::X * 5.0);
    let pig = g.mobs.spawn(Kind::Pig, FEET + DVec3::X * 20.0, false, false);
    let cow = g.mobs.spawn(Kind::Cow, FEET + DVec3::X * 6.0, false, false);
    g.player.set_mode(GameMode::Spectator);
    tick(&mut g, &mut w);
    run(&mut g, &mut w, PLAYER, "spectate @e[type=pig,limit=1]");
    run(&mut g, &mut w, yi, "ride @s mount @e[type=cow,limit=1]");
    ticks(&mut g, &mut w, 20);
    let at = |g: &Game, m: u32| g.mobs.get(m).expect("动物应还在").pos;
    assert!(pos(&g, PLAYER).distance(at(&g, pig)) < 1.0, "甲附在猪身上，在 {}", pos(&g, PLAYER));
    assert!((pos(&g, yi) - at(&g, cow)).with_y(0.0).length() < 1.0, "乙骑着牛，在 {}", pos(&g, yi));
    assert!(pos(&g, yi).distance(at(&g, pig)) > 5.0, "乙没被拖到猪那里");
    assert!(g.cmd.engine.watching().is_some() && on(&mut g, yi, |g| g.cmd.engine.watching().is_none()), "只有甲附着");
    let rides = |g: &mut Game, id| on(g, id, |g| g.cmd.engine.rides(sim::commands::EntityId::Player(id)).is_some());
    assert!(rides(&mut g, yi) && !rides(&mut g, PLAYER), "只有乙骑着");
    assert!(rides(&mut g, yi), "换来换去以后还骑着");
}

// multi-player / 世界里的事算在对的人头上 / 谁打死的算谁的
#[test]
fn 谁打死的算谁的() {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    let yi = join(&mut g, "乙", 2, FEET + DVec3::X * 5.0);
    run(&mut g, &mut w, PLAYER, "scoreboard objectives add k totalKillCount");
    run(&mut g, &mut w, PLAYER, "scoreboard players set @s k 0");
    run(&mut g, &mut w, yi, "scoreboard players set @s k 0");
    let hen = g.mobs.spawn(Kind::Chicken, FEET + DVec3::X * 6.0, false, false);
    let i = g.mobs.find(hen).unwrap();
    g.mobs.list[i].health = 0.5;
    tick(&mut g, &mut w);
    on(&mut g, yi, |g| g.act(Action::Attack { entity: Pointed::Mob(hen) }, &mut w));
    assert!(!g.mobs.get(hen).unwrap().alive(), "前提：打死了");
    ticks(&mut g, &mut w, 2);
    assert_eq!(run(&mut g, &mut w, yi, "scoreboard players get @s k"), 1, "乙的");
    assert_eq!(run(&mut g, &mut w, PLAYER, "scoreboard players get @s k"), 0, "甲的");
}

// ---------------- 睡觉按人数跳夜 ----------------

/// 第 `i` 张床的床头。
fn bed(i: usize) -> IVec3 {
    IVec3::new(i as i32 * 10, 64, 0)
}

/// 夜里（15000），平地上一人一张床，人都站在床边。
fn night(modes: &[GameMode], percentage: i32) -> (Game, Flat, Vec<u32>) {
    let r = reg();
    let head = r.with(r.with(r.default_of("red_bed").expect("应有红床"), "facing", "north"), "part", "head");
    let foot = r.with(head, "part", "foot");
    let (mut w, beside) = (Flat::default(), |i| bed(i).as_dvec3() + DVec3::new(2.5, 0.0, 0.5));
    let mut g = game_at(beside(0));
    g.player.mode = modes[0];
    for (i, &mode) in modes.iter().enumerate() {
        w.apply(&[(bed(i).to_array(), head), ((bed(i) + IVec3::Z).to_array(), foot)]);
        if i > 0 {
            g.join(person(["甲", "乙", "丙"][i], i as u128 + 1, beside(i), mode));
        }
    }
    assert!(g.lv.game_rules.set(Rule::PLAYERS_SLEEPING_PERCENTAGE, percentage));
    g.time.set(15000.0);
    g.lv.day = 15000.0;
    assert!(g.lv.is_night(), "前提：夜里");
    let ids = g.ids();
    assert_eq!(ids.len(), modes.len(), "前提：人都在");
    (g, w, ids)
}

fn lie(g: &mut Game, w: &Flat, id: u32, i: usize) {
    on(g, id, |g| {
        g.lie_down(bed(i), w);
        assert!(g.sleep.is_some(), "前提：第 {i} 个人躺下了");
    });
}

/// 这个人收到的 `key` 这条提示，各带着哪些数。
fn said(g: &mut Game, id: u32, key: &str) -> Vec<Vec<i32>> {
    let nums = |args: &[Arg]| args.iter().map(|a| if let Arg::Num(n) = a { *n } else { panic!("{key} 的参数应是数，是 {a:?}") }).collect();
    on(g, id, |g| g.out.iter().filter_map(|o| if let Out::Say(k, args) = o { (*k == key).then(|| nums(args)) } else { None }).collect())
}

/// 走到躺着的人都起来；200 刻还没有就失败。返回那时的时刻。
fn until_up(g: &mut Game, w: &mut Flat) -> f64 {
    for _ in 0..200 {
        tick(g, w);
        if g.ids().into_iter().all(|id| on(g, id, |g| g.sleep.is_none())) {
            return g.time.now();
        }
    }
    panic!("200 刻还有人躺着，现在是 {}", g.time.now());
}

const DAWN: std::ops::Range<f64> = 24000.0..24100.0;

// multi-player / 睡觉按人数跳夜 / 要所有人
#[test]
fn 要所有人() {
    let (mut g, mut w, ids) = night(&[GameMode::Survival; 3], 100);
    lie(&mut g, &w, ids[0], 0);
    lie(&mut g, &w, ids[1], 1);
    ticks(&mut g, &mut w, 150);
    assert_eq!(g.time.now(), 15150.0, "只躺了两个：时间照平常走");
    for &id in &ids {
        assert_eq!(said(&mut g, id, "sleep.players_sleeping"), [[2, 3]], "{id} 收到的提示");
        assert_eq!(said(&mut g, id, "sleep.skipping_night"), Vec::<Vec<i32>>::new(), "还没够");
    }
    for &id in &ids[..2] {
        assert!(on(&mut g, id, |g| g.sleep.is_some()), "前提：先躺的还躺着");
    }
    lie(&mut g, &w, ids[2], 2);
    let now = until_up(&mut g, &mut w);
    assert!(DAWN.contains(&now), "起来的时候该是早上，现在是 {now}");
}

// multi-player / 睡觉按人数跳夜 / 一半就够
#[test]
fn 一半就够() {
    let (mut g, mut w, ids) = night(&[GameMode::Survival; 3], 50);
    lie(&mut g, &w, ids[0], 0);
    lie(&mut g, &w, ids[1], 1);
    let now = until_up(&mut g, &mut w);
    assert!(DAWN.contains(&now), "躺了两个就该跳到早上，现在是 {now}");
    for &id in &ids {
        assert_eq!(said(&mut g, id, "sleep.skipping_night").len(), 1, "{id} 收到的提示");
    }
}

// player-movement / 服务端挪他 / 传送时说了朝向：躺下、起床的朝向和服务端以为的一样也说绝对的
#[test]
fn 躺下起床朝向总要说() {
    let (mut g, mut w, ids) = night(&[GameMode::Survival; 2], 100);
    (g.walks, g.spawned) = (Some(Default::default()), true);
    let beside = g.player.pos;
    let said = |g: &mut Game, w: &mut Flat| {
        ticks(g, w, 2);
        std::mem::take(&mut g.walks.as_mut().unwrap().out).into_iter().map(|p| p.turn).collect::<Vec<_>>()
    };
    said(&mut g, &mut w);
    // 头一遍看起床以后朝哪，第二遍躺下以前就朝那边：服务端看来一直没有转过
    let mut up = [0.0; 2];
    for round in 0..2 {
        (g.player.pos, g.player.y_rot, g.player.x_rot) = (beside, up[0], up[1]);
        said(&mut g, &mut w);
        lie(&mut g, &w, ids[0], 0);
        assert_eq!(said(&mut g, &mut w), [Turn::to(up)], "第 {round} 遍躺下");
        g.wake(&mut w);
        let now = [g.player.y_rot, g.player.x_rot];
        assert!(round == 0 || now == up, "前提：第二遍起床没有转");
        up = now;
        assert_eq!(said(&mut g, &mut w), [Turn::to(up)], "第 {round} 遍起床");
    }
}

// multi-player / 睡觉按人数跳夜（一张床一个人，BedBlock.useWithoutItem）
#[test]
fn 床上有人就躺不上去() {
    let (mut g, w, ids) = night(&[GameMode::Survival; 2], 100);
    lie(&mut g, &w, ids[0], 0);
    let beside = pos(&g, ids[0]) + DVec3::X * 1.5;
    on(&mut g, ids[1], |g| {
        g.player.pos = beside;
        g.lie_down(bed(0), &w);
        assert!(g.sleep.is_none(), "甲躺着，乙躺不上去");
        assert!(g.spawn.is_none(), "也不改重生点");
    });
    assert_eq!(said(&mut g, ids[1], "block.minecraft.bed.occupied").len(), 1, "乙收到的提示");
    assert!(g.sleep.is_some(), "甲还躺着");
}

// multi-player / 睡觉按人数跳夜 / 旁观的不算
#[test]
fn 旁观的不算() {
    let (mut g, mut w, ids) = night(&[GameMode::Survival, GameMode::Spectator], 100);
    lie(&mut g, &w, ids[0], 0);
    let now = until_up(&mut g, &mut w);
    assert!(DAWN.contains(&now), "只有甲算数，该跳到早上，现在是 {now}");
    // 对照：乙是生存模式就不够
    let (mut g, mut w, ids) = night(&[GameMode::Survival; 2], 100);
    lie(&mut g, &w, ids[0], 0);
    ticks(&mut g, &mut w, 150);
    assert_eq!(g.time.now(), 15150.0, "对照：两个人只躺了一个");
}

// ---------------- 玩家打玩家 ----------------

/// 甲拿着铁剑、蓄满了力，乙站在 2 格外。
fn duel(mode: GameMode) -> (Game, Flat, u32) {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    g.inv.items[0] = st("iron_sword", 1);
    let mut b = person("乙", 2, FEET + DVec3::Z * 2.0, mode);
    b.player.flying = false;
    let yi = g.join(b);
    ticks(&mut g, &mut w, 30);
    assert!(g.hands_on.attack_strength() >= 13, "前提：铁剑一秒 1.6 下，13 刻蓄满，现在是 {}", g.hands_on.attack_strength());
    assert_eq!((g.id, health(&g, yi)), (PLAYER, 20.0), "前提：乙满血");
    (g, w, yi)
}

fn attack(g: &mut Game, w: &mut Flat, id: u32) {
    g.act(Action::Attack { entity: Pointed::Player(id) }, w);
}

// multi-player / 玩家打玩家 / 打中
#[test]
fn 打中() {
    let (mut g, mut w, yi) = duel(GameMode::Survival);
    let before = pos(&g, yi);
    attack(&mut g, &mut w, yi);
    assert_eq!(health(&g, yi), 14.0, "铁剑 6 点");
    assert_eq!(g.inv.items[0].clone().map(|s| s.damage), Some(1), "甲的剑磨损 1");
    ticks(&mut g, &mut w, 5);
    assert!(pos(&g, yi).z - before.z > 0.3, "乙应往后（+z）退，从 {before} 到 {}", pos(&g, yi));
    assert_eq!((health(&g, PLAYER), pos(&g, PLAYER)), (20.0, FEET), "甲自己没事");
}

// multi-player / 玩家打玩家 / 打中（工具磨损 2；钻石锄、下界合金锄的伤害和速度跟空手一样，也磨损：`Item.Properties.hoe` 的 `Weapon(2)`）
#[test]
fn 锄头打人也磨损() {
    // 剪刀有耐久，但不是武器
    for (name, worn) in [("iron_hoe", 2), ("diamond_hoe", 2), ("shears", 0)] {
        let (mut g, mut w, yi) = duel(GameMode::Survival);
        g.inv.items[0] = st(name, 1);
        attack(&mut g, &mut w, yi);
        assert!(health(&g, yi) < 20.0, "前提：{name} 打中了");
        assert_eq!(g.inv.items[0].clone().map(|s| s.damage), Some(worn), "{name}");
    }
}

// multi-player / 玩家打玩家 / 打中（死了的话死因是甲打的）
#[test]
fn 打死了死因是甲() {
    let (mut g, mut w, yi) = duel(GameMode::Survival);
    on(&mut g, yi, |g| g.player.vitals.health = 5.0);
    attack(&mut g, &mut w, yi);
    let dead = g.body_of(yi).unwrap().vitals.dead.clone().expect("乙应死了");
    assert!(dead.contains("death.attack.player") && dead.contains('甲'), "死因应是甲打的，是 {dead:?}");
    assert!(g.player.alive(), "甲活着");
}

// multi-player / 玩家打玩家（剑的横扫带到旁边的玩家，Player.sweepAttack）
#[test]
fn 横扫带到旁边的玩家() {
    // 打的是玩家
    let (mut g, mut w, yi) = duel(GameMode::Survival);
    let at = pos(&g, yi);
    let bing = join(&mut g, "丙", 3, at + DVec3::X);
    let ding = join(&mut g, "丁", 4, at + DVec3::X * 4.0);
    attack(&mut g, &mut w, yi);
    assert_eq!([yi, bing, ding].map(|id| health(&g, id)), [14.0, 19.0, 20.0], "正中的 6 点，旁边的 1 点，够不着的没事");
    // 打的是牛
    let (mut g, mut w, yi) = duel(GameMode::Survival);
    let at = pos(&g, yi) - DVec3::X;
    let cow = g.mobs.spawn(Kind::Cow, at, false, false);
    g.act(Action::Attack { entity: Pointed::Mob(cow) }, &mut w);
    assert!(g.mobs.get(cow).unwrap().health < 10.0, "前提：牛挨了打");
    assert_eq!((health(&g, yi), health(&g, PLAYER)), (19.0, 20.0), "旁边的乙 1 点，甲自己没事");
}

// multi-player / 玩家打玩家 / 规则关着
#[test]
fn 规则关着() {
    let (mut g, mut w, yi) = duel(GameMode::Survival);
    assert!(g.lv.game_rules.on(Rule::PVP), "新世界 pvp 开着");
    assert!(g.lv.game_rules.set(Rule::PVP, 0));
    let before = pos(&g, yi);
    attack(&mut g, &mut w, yi);
    ticks(&mut g, &mut w, 5);
    assert_eq!(health(&g, yi), 20.0, "乙不掉血");
    assert!(pos(&g, yi).distance(before) < 1e-6, "也不后退");
}

// multi-player / 玩家打玩家（需求正文：对方是创造或旁观模式时打不着）
#[test]
fn 创造和旁观的打不着() {
    for mode in [GameMode::Creative, GameMode::Spectator] {
        let (mut g, mut w, yi) = duel(mode);
        attack(&mut g, &mut w, yi);
        assert_eq!(health(&g, yi), 20.0, "{mode:?} 不掉血");
        assert_eq!(g.body_of(yi).unwrap().delta.with_y(0.0), DVec3::ZERO, "{mode:?} 不后退");
    }
}

// 补充：站在世界边界外面的打不着（和生物一样，ServerGamePacketListenerImpl）
#[test]
fn 边界外面的打不着() {
    let (mut g, mut w, yi) = duel(GameMode::Survival);
    let all = g.lv.border.size();
    g.lv.border.set_size(4.0);
    let bounds = g.lv.border.bounds();
    assert!(bounds.has_block(FEET.floor().as_ivec3()) && !bounds.has_block(pos(&g, yi).floor().as_ivec3()), "前提：甲在里面，乙在外面");
    attack(&mut g, &mut w, yi);
    assert_eq!(health(&g, yi), 20.0, "乙在外面，不掉血");
    g.lv.border.set_size(all);
    attack(&mut g, &mut w, yi);
    assert_eq!(health(&g, yi), 14.0, "边界放大以后照打，蓄的力也没白费");
}

// ---------------- 补充：0 号位空着、换人 ----------------

// 补充：没人在场时世界照走，再进来的人坐 0 号位
#[test]
fn 没人在场也走刻() {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    g.inv.items[0] = st("diamond", 3);
    g.mobs.spawn(Kind::Cow, FEET + DVec3::X * 4.0, false, false);
    tick(&mut g, &mut w);
    let gone = g.leave(PLAYER).expect("甲应在场");
    assert_eq!(gone.inv.items[0], st("diamond", 3), "甲的东西交回来");
    assert!(!g.present && g.ids().is_empty(), "没人了");
    let (time, count) = (g.time.now(), g.ticks);
    for _ in 0..100 {
        assert!(tick(&mut g, &mut w).people.is_empty());
    }
    assert_eq!((g.time.now() - time, g.ticks - count), (100.0, 100), "时间照走");

    let at = DVec3::new(7.5, 64.0, 7.5);
    let yi = join(&mut g, "乙", 2, at);
    assert_eq!((yi, g.id, g.present), (PLAYER, PLAYER, true), "进来的人坐 0 号位");
    assert_eq!(tick(&mut g, &mut w).people.iter().map(|p| p.0).collect::<Vec<_>>(), [PLAYER]);
    assert_eq!((g.cmd.me.name.as_str(), g.player.mode), ("乙", GameMode::Survival));
    assert!(g.player.pos.distance(at) < 1e-6, "乙在自己的位置上，在 {}", g.player.pos);
    assert_eq!(has(&mut g, PLAYER, "diamond"), 0, "甲的东西不在乙身上");
}

// 补充：0 号位的人走了，下一个人补上，各自的东西没串
#[test]
fn 零号位走了下一个补上() {
    let (mut g, mut w) = (game_at(FEET), Flat::default());
    let at = [FEET, DVec3::new(10.5, 64.0, 0.5), DVec3::new(20.5, 64.0, 0.5)];
    let yi = join(&mut g, "乙", 2, at[1]);
    let bing = join(&mut g, "丙", 3, at[2]);
    for (id, name) in [(PLAYER, "diamond"), (yi, "stone"), (bing, "dirt")] {
        on(&mut g, id, |g| g.inv.items[0] = st(name, 1));
    }
    tick(&mut g, &mut w);
    let gone = g.leave(PLAYER).expect("甲应在场");
    assert_eq!((gone.me.name.as_str(), gone.inv.items[0].clone(), gone.player.pos), ("甲", st("diamond", 1), FEET), "交回来的是甲的");
    assert_eq!((g.present, g.id, g.ids()), (true, yi, vec![yi, bing]), "乙补上，编号不变");
    ticks(&mut g, &mut w, 10);
    for (id, name, item, at) in [(yi, "乙", "stone", at[1]), (bing, "丙", "dirt", at[2])] {
        let got = on(&mut g, id, |g| (g.cmd.me.name.clone(), g.inv.items[0].clone(), g.player.pos));
        assert_eq!(got, (name.to_string(), st(item, 1), at));
    }
    // 甲的编号空出来了，再来的人用它
    let ding = join(&mut g, "丁", 4, FEET);
    assert_eq!(ding, PLAYER);
    tick(&mut g, &mut w);
    assert_eq!(on(&mut g, ding, |g| g.inv.items.iter().flatten().count()), 0, "丁身上没有甲的东西");
    assert_eq!(has(&mut g, yi, "stone"), 1);
}
