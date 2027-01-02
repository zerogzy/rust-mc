//! 场景测试：物品冷却的规则（openspec 变更 vanilla-extra-shields，`specs/vanilla-extra-shields/spec.md` 的「物品冷却」）。
//! 发给谁、存不存在 `crates/server/tests/scenario/net_item_cooldowns.rs`，客户端收下以后怎样在
//! `crates/client/src/scenario_item_cooldowns.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 写的时候还没有盾牌，用底层有的东西代替：面包（按住右键用）、石头（右键放下）。冷却按组记，和是什么物品无关。
//! 「第 n 刻」是加上冷却以后走完了 n 刻。

use game::access::EditWorld;
use game::interact::Event;
use game::{Action, Game, NoHost, PlayerAct};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::item::{Name, Slot, Stack};
use sim::level::{BlockEntity, kind};
use sim::player::GameMode;
use sim::uses::Menu;
use std::collections::HashMap;
use world::{AIR, BlockId, STONE, reg};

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
    fn roof(&self, x: i32, z: i32) -> i32 {
        (0..80).rev().find(|&y| self.block(x, y, z) != AIR).map_or(0, |y| y + 1)
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 冷却多少刻。
const LONG: u32 = 100;

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "前提：物品表里有 {name}");
    s
}

struct Rig {
    g: Game,
    w: Flat,
    /// 加上冷却以后走了几刻。
    n: u32,
}

impl Rig {
    /// 饿着的生存玩家，站在石头地上，两手拿着这些。
    fn new(main: Slot, off: Slot) -> Rig {
        let mut g = Game::new(FEET, GameMode::Survival);
        g.player.on_ground = true;
        g.spawned = true;
        g.player.vitals.food = 10;
        g.inv = Default::default();
        (g.inv.items[0], g.inv.offhand, g.inv.selected) = (main, off, 0);
        Rig { g, w: Flat::default(), n: 0 }
    }

    /// 给这种物品加 [`LONG`] 刻冷却。
    fn cool(&mut self, name: &str) {
        self.g.player.cooldowns.add(&st(name, 1).unwrap(), LONG as i32);
        self.n = 0;
    }

    fn tick(&mut self) {
        let round = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        assert!(round.ran, "前提：世界走了");
        self.n += 1;
    }

    /// 对着天右键一次。返回哪只手开始用了：主手 false，副手 true。
    fn press(&mut self) -> Option<bool> {
        self.g.act(Action::UseItem, &mut self.w);
        self.g.hands_on.eating.map(|e| e.off)
    }

    /// 松开右键；下一刻才放下（`Interact::eat`）。
    fn let_go(&mut self) {
        self.hand(PlayerAct::ReleaseUseItem);
        self.tick();
        assert!(self.g.hands_on.eating.is_none(), "前提：松手就停下");
    }

    fn hand(&mut self, action: PlayerAct) {
        self.g.act(Action::PlayerAction { action, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut self.w);
    }

    /// 右键点 `pos` 的这一面。
    fn click(&mut self, pos: IVec3, normal: IVec3) {
        let hit = BlockHit { pos, normal, point: pos.as_dvec3() + 0.5 + normal.as_dvec3() * 0.5, inside: false };
        self.g.act(Action::UseItemOn { hit }, &mut self.w);
    }

    fn at(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    /// 从现在到第 99 刻，每刻都右键，都用不了；第 100 刻起能用，用的是 `off` 那只手。
    #[track_caller]
    fn blocked_until_the_end(&mut self, off: bool) {
        assert!(self.n < LONG - 1, "前提：还在冷却当中，第 {} 刻", self.n);
        assert_eq!(self.press(), None, "第 {} 刻", self.n);
        while self.n < LONG - 1 {
            self.tick();
            assert_eq!(self.press(), None, "第 {} 刻还用不了", self.n);
        }
        self.tick();
        assert_eq!(self.press(), Some(off), "第 {} 刻能用了", self.n);
    }
}

// vanilla-extra-shields / 物品冷却 / 冷却中用不了
#[test]
fn 冷却中用不了() {
    let bread = st("bread", 3);
    // 两只手都拿着、只在主手、只在副手
    for (main, off, hand) in [(bread.clone(), bread.clone(), false), (bread.clone(), None, false), (None, bread, true)] {
        let mut r = Rig::new(main.clone(), off.clone());
        assert_eq!(r.press(), Some(hand), "前提：没有冷却时能用");
        r.let_go();
        r.cool("bread");
        r.blocked_until_the_end(hand);
        assert_eq!((r.g.inv.items[0].clone(), r.g.inv.offhand), (main, off), "一个都没少");
    }
}

// vanilla-extra-shields / 物品冷却 / 冷却中用不了（对着方块用的：放石头）
#[test]
fn 冷却中放不下方块() {
    let (floor, above) = (IVec3::new(0, 63, 2), IVec3::new(0, 64, 2));
    for off in [false, true] {
        let three = st("stone", 3);
        let mut r = if off { Rig::new(None, three.clone()) } else { Rig::new(three.clone(), None) };
        r.cool("stone");
        r.click(floor, IVec3::Y);
        assert_eq!(r.at(above), AIR, "刚加上冷却，副手 {off}");
        while r.n < LONG - 1 {
            r.tick();
            r.click(floor, IVec3::Y);
            assert_eq!(r.at(above), AIR, "第 {} 刻还放不下，副手 {off}", r.n);
        }
        assert_eq!(if off { r.g.inv.offhand.clone() } else { r.g.inv.items[0].clone() }, three, "没放下就不少");
        r.tick();
        r.click(floor, IVec3::Y);
        assert_eq!(r.at(above), STONE, "第 {} 刻放下了，副手 {off}", r.n);
        assert_eq!(if off { r.g.inv.offhand } else { r.g.inv.items[0].clone() }, st("stone", 2), "放下的少一个");
    }
}

// vanilla-extra-shields / 物品冷却（正文：冷却中的物品不能用，两只手各查各的）
#[test]
fn 一只手在冷却另一只照用() {
    let (bread, apple) = (st("bread", 3), st("apple", 3));
    for (main, off, hand) in [(bread.clone(), apple.clone(), true), (apple, bread, false)] {
        let mut r = Rig::new(main, off);
        r.cool("bread");
        assert_eq!(r.press(), Some(hand), "用的是苹果那只手");
    }
    // 对着方块：主手的石头在冷却，放下的是副手的泥土
    let mut r = Rig::new(st("stone", 3), st("dirt", 3));
    r.cool("stone");
    r.click(IVec3::new(0, 63, 2), IVec3::Y);
    assert!(reg().same_block(r.at(IVec3::new(0, 64, 2)), world::id_of("dirt").expect("应有泥土")), "放下的是泥土");
    assert_eq!((r.g.inv.items[0].clone(), r.g.inv.offhand), (st("stone", 3), st("dirt", 2)));
}

// vanilla-extra-shields / 物品冷却（正文：不能用的是物品，方块自己的反应照旧）
#[test]
fn 拿着冷却中的东西照样开门() {
    let r0 = reg();
    let door = r0.default_of("oak_door").expect("应有橡木门");
    let half = |h| [("half", h), ("open", "false")].into_iter().fold(door, |id, (k, v)| r0.with(id, k, v));
    let low = IVec3::new(0, 64, 2);
    let three = st("stone", 3);
    let mut r = Rig::new(three.clone(), three.clone());
    r.w.apply(&[(low.to_array(), half("lower")), ((low + IVec3::Y).to_array(), half("upper"))]);
    r.cool("stone");
    r.click(low, IVec3::NEG_Z);
    assert_eq!(r0.get(r.at(low), "open"), Some("true"), "门开了");
    assert_eq!((r.g.inv.items[0].clone(), r.g.inv.offhand), (three.clone(), three.clone()), "石头没用掉");
    assert!(r.g.player.cooldowns.is_on_cooldown(&three.unwrap()), "石头还在冷却");
}

// vanilla-extra-shields / 物品冷却（正文：不能用的是物品，方块自己的反应照旧）
#[test]
fn 拿着冷却中的东西照样开箱子() {
    let at = IVec3::new(0, 64, 2);
    let id = world::id_of("chest").expect("应有箱子");
    let three = st("stone", 3);
    let mut r = Rig::new(three.clone(), three.clone());
    r.w.apply(&[(at.to_array(), id)]);
    r.g.lv.restore(at, kind(id), BlockEntity { items: vec![None; sim::level::slot_count(id)], ..Default::default() });
    r.cool("stone");
    r.click(at, IVec3::NEG_Z);
    let events = &r.g.hands_on.events;
    assert!(events.iter().any(|e| matches!(e, Event::Open(Menu::Chest(p, _)) if *p == at)), "箱子打开了：{events:?}");
    assert_eq!((r.g.inv.items[0].clone(), r.g.inv.offhand), (three.clone(), three), "石头没用掉");
}

// vanilla-extra-shields / 物品冷却 / 换一格不清冷却（丢掉再捡起来）
#[test]
fn 丢掉再捡起来还在冷却() {
    let bread = st("bread", 3);
    let mut r = Rig::new(bread.clone(), None);
    r.cool("bread");
    (0..10).for_each(|_| r.tick());
    r.hand(PlayerAct::DropAllItems);
    assert_eq!(r.g.inv.items[0], None, "前提：丢掉了");
    assert_eq!(r.g.drops.list.len(), 1, "前提：在地上");
    // 挪回脚下，等能捡的时候就捡起来
    let d = &mut r.g.drops.list[0];
    (d.pos, d.old, d.delta) = (FEET, FEET, DVec3::ZERO);
    while r.g.inv.items[0].is_none() {
        assert!(r.n < 80, "前提：冷却完以前捡得起来");
        r.tick();
    }
    assert_eq!(r.g.inv.items[0], bread, "前提：捡回来的是那一组");
    r.blocked_until_the_end(false);
}

// vanilla-extra-shields / 物品冷却 / 换一格不清冷却（换成同一种的另一组）
#[test]
fn 换成另一组还在冷却() {
    let named = st("bread", 1).map(|s| s.with_title(Name::new("另一个")));
    let mut r = Rig::new(st("bread", 3), None);
    (r.g.inv.items[1], r.g.inv.items[2]) = (named.clone(), st("apple", 1));
    r.cool("bread");
    r.tick();
    // 换到别的物品上能用，说明换格子以后右键是有反应的
    r.g.act(Action::SetCarriedItem { slot: 2 }, &mut r.w);
    assert_eq!(r.press(), Some(false), "前提：苹果能用");
    r.let_go();
    r.g.act(Action::SetCarriedItem { slot: 1 }, &mut r.w);
    assert_eq!(r.g.inv.selected_stack(), named, "前提：手里换成了另一组");
    r.blocked_until_the_end(false);
}

// vanilla-extra-shields / 物品冷却 / 冷却中用不了（自己在客户端走路的人，专用服务器上都是）
#[test]
fn 联机的人冷却也会完() {
    let bread = st("bread", 3);
    let mut r = Rig::new(bread, None);
    r.g.walks = Some(Default::default());
    r.cool("bread");
    r.blocked_until_the_end(false);
}

// vanilla-extra-shields / 物品冷却（正文：照 `ItemCooldowns` 每刻走，睡着、死了也走）
#[test]
fn 睡着和死了冷却照走() {
    let bread = st("bread", 3);
    let bed = IVec3::new(0, 64, 2);
    let mut r = Rig::new(bread.clone(), None);
    r.w.apply(&[(bed.to_array(), world::id_of("red_bed").expect("应有红床"))]);
    r.g.sleep = Some((bed, 0));
    r.cool("bread");
    (0..50).for_each(|_| r.tick());
    assert!(r.g.sleep.is_some(), "前提：还睡着");
    assert_eq!(r.g.player.cooldowns.percent(&bread.clone().unwrap(), 0.0), 0.5, "睡着走了 50 刻");

    let mut r = Rig::new(bread.clone(), None);
    r.cool("bread");
    r.g.player.vitals.dead = Some(String::new());
    r.g.player.vitals.health = 0.0;
    (0..50).for_each(|_| r.tick());
    assert!(!r.g.player.alive(), "前提：死着");
    assert_eq!(r.g.player.cooldowns.percent(&bread.unwrap(), 0.0), 0.5, "死了走了 50 刻");
}
