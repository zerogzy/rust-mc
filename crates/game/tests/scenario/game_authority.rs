//! 场景测试：只用权威 crate，交互由动作驱动（openspec 变更 game-crate，`specs/game-authority/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::access::EditWorld;
use game::{Action, Game, Out, PlayerAct, Pointed};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::item::Stack;
use sim::level::Event as Lv;
use sim::mob::Kind;
use sim::player::{GameMode, Keys, Options};
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

/// y < 64 是石头，改过的格子记在表里。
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

/// 脚下那格（石头地面）。
const FLOOR: IVec3 = IVec3::new(0, 63, 0);

/// 生存模式，站在石头地上，两手空着。
fn game() -> Game {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.player.on_ground = true;
    (g.inv.items, g.inv.offhand) = ([const { None }; 36], None);
    g
}

/// 手的一刻，中间不发动作。
fn hands(g: &mut Game, w: &mut Flat) {
    if !g.hands_begin(w) {
        g.hands_end(w);
    }
}

fn dig(action: PlayerAct) -> Action {
    Action::PlayerAction { action, pos: FLOOR, direction: IVec3::Y }
}

fn block(w: &Flat, p: IVec3) -> BlockId {
    w.block(p.x, p.y, p.z)
}

// game-authority / 权威逻辑不依赖图形 / 单独能跑
#[test]
fn 单独能跑一百刻() {
    let mut w = Flat::default();
    let mut g = Game::new(DVec3::new(0.5, 70.0, 0.5), GameMode::Survival);
    let start = g.time.now();
    for _ in 0..100 {
        hands(&mut g, &mut w);
        g.world_tick(&mut w, false);
        g.settle(&game::access::Sight(&w));
        g.body_tick(&mut w, Keys::default(), &Options::default(), true, None);
        g.pass_time();
    }
    assert_eq!(g.time.now() - start, 100.0);
    assert!(g.player.on_ground && g.player.pos.y == 64.0, "应落到地上，现在在 {}", g.player.pos);
    assert!(!g.out.iter().any(|o| matches!(o, Out::Note(..))));
}

// game-authority / 交互由动作驱动 / 挖方块
#[test]
fn 开始挖以后每刻推进_满了就碎() {
    let (mut g, mut w) = (game(), Flat::default());
    g.inv.items[0] = Stack::named("iron_pickaxe", 1);
    assert!(!g.act(dig(PlayerAct::StartDestroyBlock), &mut w).instant);
    let mut last = 0.0;
    let mut n = 0;
    while block(&w, FLOOR) != AIR {
        hands(&mut g, &mut w);
        n += 1;
        assert!(n < 50, "挖了 50 刻还没碎");
        if block(&w, FLOOR) != AIR {
            let (on, now) = g.hands_on.digging();
            assert!(on && now > last, "第 {n} 刻进度没动：{last} → {now}");
            last = now;
        }
    }
    assert_eq!(n, 8, "铁镐挖石头 8 刻");
    assert!(g.lv.events.iter().any(|e| matches!(e, Lv::Pop { stack, .. } if stack.name() == "cobblestone")));
    assert_eq!(g.inv.items[0].clone().unwrap().damage, 1, "工具应磨损 1 点");
}

/// 挖掉一个方块掉几点耐久照 `Tool.damagePerBlock`：剑 2，没有这个组件的不掉。一碰就碎的只有剪刀掉。
#[test]
fn 挖方块掉几点耐久() {
    // 泥土徒手也挖得快
    for (name, dug, want) in [("iron_pickaxe", "dirt", 1), ("iron_sword", "dirt", 2), ("shears", "dirt", 1), ("elytra", "dirt", 0), ("iron_sword", "short_grass", 0), ("shears", "short_grass", 1)] {
        let (mut g, mut w) = (game(), Flat::default());
        w.apply(&[(FLOOR.to_array(), world::id_of(dug).unwrap())]);
        g.inv.items[0] = Stack::named(name, 1);
        assert!(g.inv.items[0].clone().is_some_and(|s| s.durability() > 0), "前提：{name} 有耐久");
        g.act(dig(PlayerAct::StartDestroyBlock), &mut w);
        (0..60).for_each(|_| if block(&w, FLOOR) != AIR { hands(&mut g, &mut w) });
        assert_eq!(block(&w, FLOOR), AIR, "前提：{name} 挖掉了 {dug}");
        assert_eq!(g.inv.items[0].clone().unwrap().damage, want, "{name} 挖 {dug}");
    }
}

// game-authority / 交互由动作驱动 / 中途放弃
#[test]
fn 挖到一半放弃() {
    let (mut g, mut w) = (game(), Flat::default());
    g.inv.items[0] = Stack::named("iron_pickaxe", 1);
    g.act(dig(PlayerAct::StartDestroyBlock), &mut w);
    for _ in 0..4 {
        hands(&mut g, &mut w);
    }
    assert!(g.hands_on.crack().is_some(), "前提：挖出裂纹了");
    g.act(dig(PlayerAct::AbortDestroyBlock), &mut w);
    assert_eq!(g.hands_on.digging(), (false, 0.0));
    for _ in 0..20 {
        hands(&mut g, &mut w);
    }
    assert_eq!((g.hands_on.digging(), block(&w, FLOOR)), ((false, 0.0), STONE));
}

// game-authority / 交互由动作驱动 / 放方块
#[test]
fn 对着地面放石头() {
    let (mut g, mut w) = (game(), Flat::default());
    g.inv.items[0] = Stack::named("stone", 3);
    let pos = IVec3::new(0, 63, 2);
    let hit = BlockHit { pos, normal: IVec3::Y, point: DVec3::new(0.5, 64.0, 2.5), inside: false };
    let out = g.act(Action::UseItemOn { hit }, &mut w);
    assert_eq!(out.delay, Some(4), "按着右键每 4 刻一次");
    assert_eq!((block(&w, pos + IVec3::Y), g.inv.items[0].clone().unwrap().count), (STONE, 2));
}

/// 饿着、拿着 3 个面包，开始吃。
fn eating() -> (Game, Flat) {
    let (mut g, mut w) = (game(), Flat::default());
    g.inv.items[0] = Stack::named("bread", 3);
    g.player.vitals.food = 10;
    g.act(Action::UseItem, &mut w);
    assert!(g.hands_on.eating.is_some(), "前提：开始吃了");
    (g, w)
}

// game-authority / 交互由动作驱动 / 吃东西
#[test]
fn 吃够时间() {
    let (mut g, mut w) = eating();
    for _ in 0..31 {
        hands(&mut g, &mut w);
    }
    assert_eq!((g.player.vitals.food, g.inv.items[0].clone().unwrap().count), (10, 3), "第 31 刻还没吃完");
    hands(&mut g, &mut w);
    assert_eq!((g.player.vitals.food, g.inv.items[0].clone().unwrap().count), (15, 2));
}

// game-authority / 交互由动作驱动 / 松手就不吃
#[test]
fn 松手就不吃() {
    let (mut g, mut w) = eating();
    for _ in 0..15 {
        hands(&mut g, &mut w);
    }
    g.act(dig(PlayerAct::ReleaseUseItem), &mut w);
    for _ in 0..40 {
        hands(&mut g, &mut w);
    }
    assert!(g.hands_on.eating.is_none());
    assert_eq!((g.player.vitals.food, g.inv.items[0].clone().unwrap().count), (10, 3));
}

// game-authority / 交互由动作驱动 / 打动物
#[test]
fn 打动物() {
    let (mut g, mut w) = (game(), Flat::default());
    let id = g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 2.5), false, false);
    let before = g.mobs.get(id).unwrap().health;
    assert!(g.hands_on.attack_strength() > 0, "前提：蓄满了");
    g.act(Action::Attack { entity: Pointed::Mob(id) }, &mut w);
    assert!(g.mobs.get(id).unwrap().health < before);
    assert_eq!(g.hands_on.attack_strength(), 0);
}

// game-authority / 交互由动作驱动 / 目标已经不在
#[test]
fn 目标已经不在() {
    let (mut g, mut w) = (game(), Flat::default());
    g.inv.items[0] = Stack::named("bread", 3);
    g.player.vitals.food = 10;
    let strength = g.hands_on.attack_strength();
    let gone = [Pointed::Mob(99), Pointed::Frame(5), Pointed::Stand(5)];
    for entity in gone {
        let all = [Action::Attack { entity }, Action::Interact { entity, location: DVec3::ZERO }, Action::PickItemFromEntity { entity }];
        for a in all {
            assert_eq!(g.act(a.clone(), &mut w), Default::default(), "{a:?}");
        }
    }
    assert!(g.hands_on.events.is_empty() && g.hands_on.eating.is_none() && g.lv.events.is_empty());
    assert_eq!((g.hands_on.attack_strength(), g.inv.items[0].clone().unwrap().count, w.0.len()), (strength, 3, 0));
}
