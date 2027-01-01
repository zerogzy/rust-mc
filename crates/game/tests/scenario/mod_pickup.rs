//! 场景测试：捡之前拿走一部分、附近的掉落物（openspec 变更 sophisticatedbackpacks-mod，`specs/interaction-events/spec.md`）。

use game::access::EditWorld;
use game::{Game, NoHost};
use glam::DVec3;
use sim::Blocks;
use sim::hooks::{Env, ItemEntityPickupPre, ModDef, NearbyItems, Prio, Registrar, TriState, build};
use sim::item::{Slot, Stack};
use sim::player::GameMode;
use std::sync::Arc;
use world::{AIR, BlockId, STONE};

struct Flat;

impl Blocks for Flat {
    fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
        if y < 64 { STONE } else { AIR }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, _: &[([i32; 3], BlockId)]) -> bool {
        false
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

/// 装着 `init` 的一局，`at` 处地上有 10 个石头；走一刻以后 (物品栏里几个石头, 地上几个)。
fn after(init: fn(&mut Registrar), at: DVec3) -> (u32, u32) {
    let m = ModDef { id: "rmc_test_pickup", deps: &[], init };
    let hooks = Arc::new(build(&[&m], &Env::default()).unwrap_or_else(|e| panic!("应通过启动检查：{e}")));
    let mut g = Game::new(FEET, GameMode::Survival);
    g.lv.set_hooks(hooks);
    g.spawned = true;
    g.player.on_ground = true;
    g.inv = Default::default();
    g.inv.items = [const { None }; 36];
    g.drops.spawn_item(at, DVec3::ZERO, st("stone", 10).unwrap(), 0);
    g.tick(&mut Flat, &mut NoHost::default());
    let sum = |i: &mut dyn Iterator<Item = &Stack>| i.filter(|s| s.name() == "stone").map(|s| s.count as u32).sum();
    // 正在飞向玩家的不算还在地上
    (sum(&mut g.inv.items.iter().flatten()), sum(&mut g.drops.list.iter().filter(|d| d.picked.is_none()).map(|d| &d.stack)))
}

// interaction-events / 捡之前拿走一部分 / 拿走一半
#[test]
fn take_some_before_pickup() {
    assert_eq!(after(|_| {}, FEET), (10, 0), "前提：没人管时全捡进物品栏");
    assert_eq!(after(|r| r.on::<ItemEntityPickupPre>(Prio::Normal, |ev, _| ev.stack.count = 4), FEET), (4, 0));
}

// interaction-events / 捡之前拿走一部分 / 拿走以后不让捡
#[test]
fn take_some_and_refuse_the_rest() {
    let got = after(
        |r| {
            r.on::<ItemEntityPickupPre>(Prio::Normal, |ev, _| {
                assert_eq!(ev.pickup_delay, 0, "说了延迟还剩几刻");
                (ev.stack.count, ev.can_pickup) = (4, TriState::False);
            });
        },
        FEET,
    );
    assert_eq!(got, (0, 4));
}

fn vacuum(r: &mut Registrar) {
    r.on::<NearbyItems>(Prio::Normal, |ev, _| ev.items.iter_mut().for_each(|i| i.stack.count = 0));
}

// interaction-events / 附近的掉落物 / 隔着几格吸走
#[test]
fn nearby_items_can_be_taken() {
    assert_eq!(after(|_| {}, FEET + DVec3::X * 5.0), (0, 10), "前提：隔着 5 格捡不到");
    assert_eq!(after(vacuum, FEET + DVec3::X * 5.0), (0, 0));
}

// interaction-events / 附近的掉落物 / 太远的没有
#[test]
fn far_items_are_not_given() {
    assert_eq!(after(vacuum, FEET + DVec3::X * 20.0), (0, 10));
}
