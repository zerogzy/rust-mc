//! 场景测试：模组给玩家加的格子，只用权威 crate（openspec 变更 curios-mod，`specs/player-extra-slots/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。存档往返在 `crates/client/src/save.rs` 的 `extra_slots_round_trip`，
//! 登记重复、格子没有登记在 `crates/sim/src/hooks/slots.rs`。

use game::access::EditWorld;
use game::menu::{ContainerInput, SlotRef, UiAct};
use game::{Action, Game};
use glam::DVec3;
use sim::Blocks;
use sim::hooks::{Env, ModDef, SlotTable, SlotType, build};
use sim::item::{Slot, Stack};
use sim::level::Event;
use sim::player::GameMode;
use sim::vitals::Cause;
use std::collections::HashMap;
use std::sync::Arc;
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

/// 甲：两格，自己什么也不让放。
static RINGS: ModDef = ModDef { id: "rmc_test_rings", deps: &[], init: |r| r.player_slots(SlotType::new("ring").count(2)) };
/// 乙：石头放得进甲的格子。
static STONES: ModDef = ModDef { id: "rmc_test_stones", deps: &[], init: |r| r.slot_items("rmc_test_rings:ring", |i| i == STONE) };

fn st(name: &str, n: u8) -> Slot {
    Some(Stack::named(name, n).unwrap_or_else(|| panic!("物品表里应有 {name}")))
}

/// 装着这些模组、开着自己的物品栏和旁边那块面板。
fn game(mods: &[&ModDef]) -> (Game, Flat) {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.inv = Default::default();
    g.lv.set_hooks(Arc::new(build(mods, &Env::default()).expect("测试模组应通过启动检查")));
    g.inv.extra.install(&SlotTable::of(&g.lv.hooks));
    g.open_own();
    let mut w = Flat::default();
    g.act(Action::Ui(UiAct::View { creative: false, worn: true }), &mut w);
    (g, w)
}

fn click(g: &mut Game, w: &mut Flat, slot_num: i16) {
    let container_id = g.menu.id;
    g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input: ContainerInput::Pickup }, w);
}

/// 第 `k` 个额外的格子在容器里的编号。
fn num(g: &Game, k: usize) -> i16 {
    g.menu.slots.iter().position(|&s| s == SlotRef::Extra(k)).unwrap_or_else(|| panic!("容器里应有额外的第 {k} 格")) as i16
}

// player-extra-slots / 模组能给玩家加格子 / 没有模组登记
#[test]
fn 没有模组登记() {
    let (g, _) = game(&[]);
    assert!(g.inv.extra.slots.is_empty());
    assert!(!g.menu.slots.iter().any(|s| matches!(s, SlotRef::Extra(_))), "只有原版的格子：{:?}", g.menu.slots);
}

// player-extra-slots / 别的模组能往格子里加东西 / 加了放得进的东西
#[test]
fn 加了放得进的东西() {
    let (mut g, mut w) = game(&[&RINGS, &STONES]);
    let at = num(&g, 1);
    g.inv.carried = st("dirt", 1);
    click(&mut g, &mut w, at);
    assert_eq!((g.inv.carried, g.inv.extra.slots[1].clone()), (st("dirt", 1), None), "没有声明过的放不进去");
    g.inv.carried = st("stone", 1);
    click(&mut g, &mut w, at);
    assert_eq!((g.inv.carried, g.inv.extra.slots[1].clone()), (None, st("stone", 1)));
}

// player-extra-slots / 额外格子里的东西跟着玩家走 / 死亡掉落
#[test]
fn 死亡掉落() {
    for keep in [false, true] {
        let (mut g, w) = game(&[&RINGS, &STONES]);
        g.lv.game_rules.set(sim::gamerules::Rule::KEEP_INVENTORY, keep as i32);
        g.inv.extra.slots[1] = st("stone", 3);
        g.player.hurt(Cause::Void, 99.0);
        assert!(!g.player.alive(), "前提：玩家死了");
        game::bus::settle_death(&mut g.player, &mut g.inv, &w, &mut g.lv);
        let out: Vec<Stack> = g.lv.events.iter().filter_map(|e| if let Event::Scatter { stack, .. } = e { Some(stack.clone()) } else { None }).collect();
        let (kept, thrown) = if keep { (st("stone", 3), vec![]) } else { (None, vec![st("stone", 3).unwrap()]) };
        assert_eq!((g.inv.extra.slots[1].clone(), out), (kept, thrown), "死亡不掉落 = {keep}");
    }
}

// player-extra-slots / 额外格子里的东西跟着玩家走 / 权威不收格子以外的点击
#[test]
fn 格号超出登记的格子() {
    let (mut g, mut w) = game(&[&RINGS, &STONES]);
    g.inv.carried = st("stone", 2);
    g.inv.extra.slots[0] = st("stone", 1);
    let was = (g.inv.items.clone(), g.inv.armor.clone(), g.inv.carried.clone(), g.inv.extra.slots.clone(), g.inv.extra.hidden.clone());
    let past = g.menu.slots.len() as i16;
    for n in [past, past + 7, i16::MAX, -7] {
        click(&mut g, &mut w, n);
    }
    g.act(Action::Ui(UiAct::Hidden(2)), &mut w);
    g.act(Action::Ui(UiAct::Hidden(usize::MAX)), &mut w);
    assert_eq!((g.inv.items, g.inv.armor, g.inv.carried, g.inv.extra.slots.clone(), g.inv.extra.hidden.clone()), was);
}
