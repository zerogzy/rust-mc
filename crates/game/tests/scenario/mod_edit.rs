//! 场景测试：模组自己做一批改动的命令 `Cmd::Edit`（openspec 变更 effortless-mod，`specs/mod-events/spec.md`）。

use game::access::EditWorld;
use game::bus::apply;
use game::inventory::Inventory;
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::hooks::{Cmd, PlayerItems};
use sim::item::Stack;
use sim::level::Level;
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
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

const AT: IVec3 = IVec3::new(3, 64, 0);

fn run(cmds: Vec<Cmd>, inv: &mut Inventory) -> Flat {
    let (mut p, mut w, mut lv) = (Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival), Flat::default(), Level::new(1));
    apply(cmds, &mut p, inv, &mut w, &mut lv, &mut None);
    w
}

/// mod-events / 模组自己做一批改动 / 放方块并扣物品
#[test]
fn places_and_takes_items() {
    let mut inv = Inventory::default();
    inv.items = [None; 36];
    inv.items[0] = Stack::named("stone", 10);
    inv.offhand = Stack::named("torch", 2);
    let step = Cmd::edit(|cx| {
        cx.edits.set(AT, STONE);
        let s = cx.items.slots[0].expect("应看得到第 0 格");
        cx.items.slots[0] = s.with(s.count - 1);
        cx.items.slots[PlayerItems::OFFHAND] = None;
        cx.cmds.push(Cmd::Give(Stack::named("dirt", 1).unwrap()));
    });
    let w = run(vec![step], &mut inv);
    assert_eq!(w.block(AT.x, AT.y, AT.z), STONE, "世界里应有那块石头");
    assert_eq!((inv.items[0], inv.offhand), (Stack::named("stone", 9), None));
    assert_eq!(inv.items[1], Stack::named("dirt", 1), "接着执行的命令看到的是写回以后的物品栏");
}

/// mod-events / 模组自己做一批改动 / 排在前后的命令按次序
#[test]
fn runs_in_order_with_other_commands() {
    let seen: Arc<Mutex<Vec<BlockId>>> = Arc::default();
    let look = || {
        let seen = seen.clone();
        Cmd::edit(move |cx| seen.lock().unwrap().push(cx.edits.get(AT)))
    };
    run(vec![look(), Cmd::SetBlock(AT, STONE), look()], &mut Inventory::default());
    assert_eq!(*seen.lock().unwrap(), [AIR, STONE]);
}

/// mod-events / 模组自己做一批改动 / 盔甲、鼠标拿着的也写得回去
#[test]
fn writes_back_armor_and_carried() {
    let mut inv = Inventory::default();
    inv.armor[2] = Stack::named("iron_chestplate", 1);
    inv.carried = Stack::named("stone", 5);
    let step = Cmd::edit(|cx| {
        assert_eq!(cx.items.armor[2], Stack::named("iron_chestplate", 1), "看得到身上穿的");
        cx.items.armor[2] = None;
        cx.items.carried = cx.items.carried.and_then(|s| s.with(2));
    });
    run(vec![step], &mut inv);
    assert_eq!((inv.armor[2], inv.carried), (None, Stack::named("stone", 2)));
}
