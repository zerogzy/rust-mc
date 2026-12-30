//! item-behavior 能力在 client 层的场景测试（openspec 变更 mod-item-blockentity，任务 2.2，
//! specs/item-behavior/spec.md）。由子代理写。
//!
//! 只写要走按键和计时的场景：按住使用键、每刻调 `Interact::tick`（结尾会执行 `lv.events` 里的命令），
//! 到时结算。只和结算有关的场景在 `crates/sim/tests/scenario/item_behavior.rs`。
//!
//! 测试模组 `rmc_test_a` 的食物在 `crates/modtest/src/testfood.rs`；每个测试都用 `with_test_mods` 在子进程里先装测试模组。

use crate::testkit::Interact;
use crate::inventory::{Inventory, Slot, Stack};
use crate::testkit::{Flat, nobody, with_test_mods};
use glam::DVec3;
use sim::level::{Event, Level};
use sim::mob::Mobs;
use sim::player::{GameMode, Player};
use sim::vitals::Effect;
use world::BlockId;
use world::blocks::reg;

// ---------------- 测试环境 ----------------

/// 物品的背包编号；`minecraft:` 开头的原版物品也认不带命名空间的写法。
fn item(full: &str) -> BlockId {
    reg()
        .item(full)
        .or_else(|| full.strip_prefix("minecraft:").and_then(|s| reg().item(s)))
        .unwrap_or_else(|| panic!("没有物品 {full}"))
}

fn stack(full: &str, n: u8) -> Stack {
    Stack::new(item(full), n)
}

/// 一个玩家、物品栏、测试世界（y < 64 是石头）、Level 和交互状态。
struct Rig {
    p: Player,
    inv: Inventory,
    w: Flat,
    lv: Level,
    it: Interact,
    /// 走过的每一刻里出现的掉落物（从 `lv.events` 里取出来）。
    pops: Vec<(glam::IVec3, Stack)>,
}

impl Rig {
    /// 生存玩家站在 (0.5,64,0.5) 的石头上，抬头看天（右键打不到方块），饥饿值 `food`、饱和 0，手里（快捷栏第 0 格）是 `hand`。
    fn new(food: i32, hand: Slot) -> Self {
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, -90.0, true);
        p.vitals.food = food;
        p.vitals.saturation = 0.0;
        let mut inv = Inventory::default();
        inv.selected = 0;
        inv.items[0] = hand;
        Self { p, inv, w: Flat::default(), lv: Level::new(1), it: Interact::default(), pops: Vec::new() }
    }

    /// 走一刻交互，把这一刻的掉落物记下来。
    fn tick(&mut self) {
        self.it.tick(&mut self.p, false, &mut self.inv, &mut self.w, &mut self.lv, &mut nobody(&mut Mobs::new(1)));
        let pops = &mut self.pops;
        self.lv.events.retain(|e| match e {
            Event::Pop { pos, stack } => {
                pops.push((*pos, stack.clone()));
                false
            }
            _ => true,
        });
    }

    fn hand(&self) -> Slot {
        self.inv.items[self.inv.selected].clone()
    }

    /// 按住使用键最多 `max` 刻，手里这一格一变就松开；返回变的那一刻（从 1 数），一直没变是 None。
    fn eat_once(&mut self, max: u32) -> Option<u32> {
        let before = self.hand();
        self.it.use_down = true;
        for t in 1..=max {
            self.tick();
            if self.hand() != before {
                self.it.use_down = false;
                self.tick();
                return Some(t);
            }
        }
        self.it.use_down = false;
        self.tick();
        None
    }

    /// 按住使用键 `n` 刻再松开。
    fn hold(&mut self, n: u32) {
        self.it.use_down = true;
        for _ in 0..n {
            self.tick();
        }
        self.it.use_down = false;
        self.tick();
    }

    /// 物品栏 36 格和副手里某种物品的总数。
    fn total(&self, full: &str) -> u32 {
        let id = item(full);
        self.inv.items.iter().chain(std::iter::once(&self.inv.offhand)).flatten().filter(|s| s.id == id).map(|s| s.count as u32).sum()
    }
}

/// 两个状态相同的世界（饥饿值 10、饱和 0），同一刻开始按住使用键，分别吃 `a`、`b`，返回各自数量第一次变的那一刻。
fn race(a: &str, b: &str) -> (u32, u32) {
    let mut ra = Rig::new(10, Some(stack(a, 3.min(item_max(a)))));
    let mut rb = Rig::new(10, Some(stack(b, 3.min(item_max(b)))));
    let (ha, hb) = (ra.hand(), rb.hand());
    ra.it.use_down = true;
    rb.it.use_down = true;
    let (mut ta, mut tb) = (None, None);
    for t in 1..=80 {
        ra.tick();
        rb.tick();
        if ta.is_none() && ra.hand() != ha {
            ta = Some(t);
        }
        if tb.is_none() && rb.hand() != hb {
            tb = Some(t);
        }
        if ta.is_some() && tb.is_some() {
            break;
        }
    }
    (ta.unwrap_or_else(|| panic!("80 刻内没吃完 {a}")), tb.unwrap_or_else(|| panic!("80 刻内没吃完 {b}")))
}

fn item_max(full: &str) -> u8 {
    sim::item::max_stack(item(full))
}

// ---------------- 注册物品时写食物数值 ----------------

// item-behavior / 注册物品时写食物数值 / 吃完加饥饿值和饱和
#[test]
fn snack_adds_food_and_saturation() {
    with_test_mods(concat!(module_path!(), "::snack_adds_food_and_saturation"), || {
        let mut r = Rig::new(10, Some(stack("rmc_test_a:snack", 5)));
        assert!(r.eat_once(80).is_some(), "80 刻内没吃完 snack");
        assert_eq!(r.p.vitals.food, 14);
        assert!((r.p.vitals.saturation - 9.6).abs() < 1e-4, "饱和是 {}", r.p.vitals.saturation);
        assert_eq!(r.hand(), Some(stack("rmc_test_a:snack", 4)));
    });
}

// item-behavior / 注册物品时写食物数值 / 不饿吃不了
#[test]
fn full_player_cannot_eat_snack() {
    with_test_mods(concat!(module_path!(), "::full_player_cannot_eat_snack"), || {
        let mut r = Rig::new(20, Some(stack("rmc_test_a:snack", 5)));
        r.p.vitals.saturation = 5.0;
        r.hold(40);
        assert_eq!(r.hand(), Some(stack("rmc_test_a:snack", 5)));
        assert_eq!(r.p.vitals.food, 20);
        assert_eq!(r.p.vitals.saturation, 5.0);
    });
}

// item-behavior / 注册物品时写食物数值 / 标了不饿也能吃
#[test]
fn always_edible_drink_when_full() {
    with_test_mods(concat!(module_path!(), "::always_edible_drink_when_full"), || {
        let mut r = Rig::new(20, Some(stack("rmc_test_a:drink", 5)));
        r.hold(40);
        assert_eq!(r.inv.items[0].clone().map(|s| (s.id, s.count)), Some((item("rmc_test_a:drink"), 4)), "手里这一叠应少 1 个");
    });
}

// item-behavior / 注册物品时写食物数值 / 不写秒数时和面包同一刻吃完
#[test]
fn snack_finishes_same_tick_as_bread() {
    with_test_mods(concat!(module_path!(), "::snack_finishes_same_tick_as_bread"), || {
        let (snack, bread) = race("rmc_test_a:snack", "minecraft:bread");
        assert_eq!(snack, bread, "snack 第 {snack} 刻吃完，面包第 {bread} 刻");
    });
}

// item-behavior / 注册物品时写食物数值 / 写了 1.5 秒的比面包早 2 刻吃完
#[test]
fn soup_finishes_two_ticks_before_bread() {
    with_test_mods(concat!(module_path!(), "::soup_finishes_two_ticks_before_bread"), || {
        let (soup, bread) = race("rmc_test_a:soup", "minecraft:bread");
        assert_eq!(soup + 2, bread, "soup 第 {soup} 刻吃完，面包第 {bread} 刻");
    });
}

// item-behavior / 注册物品时写食物数值 / 没有食物数值的吃不了
#[test]
fn pebble_without_food_cannot_be_eaten() {
    with_test_mods(concat!(module_path!(), "::pebble_without_food_cannot_be_eaten"), || {
        let mut r = Rig::new(10, Some(stack("rmc_test_a:pebble", 5)));
        r.hold(40);
        assert_eq!(r.hand(), Some(stack("rmc_test_a:pebble", 5)));
        assert_eq!(r.p.vitals.food, 10);
        assert_eq!(r.p.vitals.saturation, 0.0);
    });
}

// ---------------- 吃完换成别的物品 ----------------

// item-behavior / 吃完换成别的物品 / 只有一个时手里变成换成的物品
#[test]
fn single_soup_becomes_bowl_in_hand() {
    with_test_mods(concat!(module_path!(), "::single_soup_becomes_bowl_in_hand"), || {
        let mut r = Rig::new(10, Some(stack("rmc_test_a:soup", 1)));
        assert!(r.eat_once(80).is_some(), "80 刻内没吃完 soup");
        assert_eq!(r.hand().map(|s| (s.id, s.count)), Some((item("minecraft:bowl"), 1)));
    });
}

// item-behavior / 吃完换成别的物品 / 多个时换成的物品进背包
#[test]
fn stew_remainder_goes_into_inventory() {
    with_test_mods(concat!(module_path!(), "::stew_remainder_goes_into_inventory"), || {
        let mut r = Rig::new(10, Some(stack("rmc_test_a:stew", 3)));
        assert_eq!(r.total("minecraft:bowl"), 0);
        assert!(r.eat_once(80).is_some(), "80 刻内没吃完 stew");
        assert_eq!(r.hand().map(|s| (s.id, s.count)), Some((item("rmc_test_a:stew"), 2)));
        assert_eq!(r.total("minecraft:bowl"), 1, "背包里应多 1 个碗");
    });
}

// item-behavior / 吃完换成别的物品 / 背包满了掉在脚下
#[test]
fn stew_remainder_drops_when_inventory_full() {
    with_test_mods(concat!(module_path!(), "::stew_remainder_drops_when_inventory_full"), || {
        let mut r = Rig::new(10, Some(stack("rmc_test_a:stew", 3)));
        let cobble = stack("minecraft:cobblestone", item_max("minecraft:cobblestone"));
        for s in r.inv.items.iter_mut().skip(1) {
            *s = Some(cobble.clone());
        }
        assert!(r.eat_once(80).is_some(), "80 刻内没吃完 stew");
        assert_eq!(r.hand().map(|s| (s.id, s.count)), Some((item("rmc_test_a:stew"), 2)));
        let bowl = item("minecraft:bowl");
        let bowls: Vec<_> = r.pops.iter().filter(|(_, s)| s.id == bowl).collect();
        assert_eq!(bowls.len(), 1, "应正好掉出一个碗的掉落物：{:?}", r.pops);
        let (pos, s) = bowls[0];
        assert_eq!(s.count, 1);
        let at = pos.as_dvec3() + DVec3::splat(0.5);
        assert!(at.distance(r.p.pos) <= 2.0, "掉落物在 {pos}，玩家在 {}", r.p.pos);
        assert_eq!(r.total("minecraft:bowl"), 0, "背包满了，碗不该进背包");
    });
}

// item-behavior / 吃完换成别的物品 / 创造模式不减也不换
#[test]
fn creative_keeps_drink_and_gets_no_bottle() {
    with_test_mods(concat!(module_path!(), "::creative_keeps_drink_and_gets_no_bottle"), || {
        let mut r = Rig::new(20, Some(stack("rmc_test_a:drink", 1)));
        r.p.set_mode(GameMode::Creative);
        r.it.use_down = true;
        r.tick();
        assert!(r.p.vitals.using, "创造模式玩家应开始吃 drink");
        // 不写秒数是 32 刻，按住 40 刻一定吃完
        for _ in 1..40 {
            r.tick();
        }
        r.it.use_down = false;
        r.tick();
        assert_eq!(r.hand().map(|s| (s.id, s.count)), Some((item("rmc_test_a:drink"), 1)));
        assert_eq!(r.total("minecraft:glass_bottle"), 0, "背包里不该多出玻璃瓶");
        let bottle = item("minecraft:glass_bottle");
        assert!(r.pops.iter().all(|(_, s)| s.id != bottle), "不该掉出玻璃瓶：{:?}", r.pops);
    });
}

// ---------------- 吃完时调用物品行为 ----------------

// item-behavior / 吃完时调用物品行为 / 没吃完不调用
#[test]
fn tonic_not_called_when_released_early() {
    with_test_mods(concat!(module_path!(), "::tonic_not_called_when_released_early"), || {
        modtest::clear_tonic_calls();
        let mut r = Rig::new(10, Some(stack("rmc_test_a:tonic", 3)));
        r.it.use_down = true;
        for _ in 1..10 {
            r.tick();
        }
        assert!(r.p.vitals.using, "按住 9 刻时应正在吃 tonic");
        // 第 10 刻松开
        r.it.use_down = false;
        for _ in 0..40 {
            r.tick();
        }
        assert!(modtest::tonic_calls().is_empty(), "行为被调用了：{:?}", modtest::tonic_calls());
        assert!(!r.p.vitals.has(Effect::FireResistance), "身上不该有抗火");
        assert_eq!(r.hand(), Some(stack("rmc_test_a:tonic", 3)));
    });
}
