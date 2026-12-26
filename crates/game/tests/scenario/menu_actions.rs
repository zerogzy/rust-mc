//! 场景测试：容器和界面由动作驱动，只用权威 crate（openspec 变更 menu-actions，`specs/game-authority/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::access::EditWorld;
use game::menu::pack::{Cell, PackAct};
use game::menu::{ContainerInput, OUTSIDE, Place, Port, SlotRef, UiAct, UiOut};
use game::pack_work::Where;
use game::{Action, Game, PlayerAct, ui};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::item::{Slot, Stack};
use sim::level::{BlockEntity, kind};
use sim::player::GameMode;
use sim::uses::Menu;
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

/// 开着的方块在哪。
const AT: IVec3 = IVec3::new(0, 64, 2);

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

fn game() -> (Game, Flat) {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.inv = Default::default();
    g.open_own();
    (g, Flat::default())
}

/// 放下 `block`，里面先放好 `items`，打开它的界面。
fn open(block: &str, menu: fn(IVec3) -> Menu, items: &[(usize, Slot)]) -> (Game, Flat) {
    let (mut g, mut w) = game();
    let id = world::id_of(block).unwrap();
    w.apply(&[(AT.to_array(), id)]);
    let mut v = vec![None; sim::level::slot_count(id)];
    for &(i, s) in items {
        v[i] = s;
    }
    if !v.is_empty() {
        g.lv.restore(AT, kind(id), BlockEntity { items: v, ..Default::default() });
    }
    g.open_menu(menu(AT), id, &mut w);
    (g, w)
}

fn chest(items: &[(usize, Slot)]) -> (Game, Flat) {
    open("chest", |p| Menu::Chest(p, None), items)
}

/// 这一格在开着的容器里的编号。
fn num(g: &Game, r: SlotRef) -> i16 {
    g.menu.slots.iter().position(|&s| s == r).unwrap_or_else(|| panic!("容器里应有 {r:?}")) as i16
}

fn click(g: &mut Game, w: &mut Flat, slot_num: i16, button_num: u8, input: ContainerInput) {
    let container_id = g.menu.id;
    g.act(Action::ContainerClick { container_id, slot_num, button_num, input }, w);
}

fn boxed(g: &Game) -> &[Slot] {
    &g.lv.entities[&AT].items
}

/// 物品栏 36 格里有东西的。
fn bag(g: &Game) -> Vec<Stack> {
    g.inv.items.iter().flatten().copied().collect()
}

// game-authority / 容器的点击由动作驱动 / 拿起和放下
#[test]
fn 拿起和放下() {
    let (mut g, mut w) = chest(&[(0, st("stone", 10))]);
    let (a, b) = (num(&g, SlotRef::Box(0)), num(&g, SlotRef::Box(1)));
    click(&mut g, &mut w, a, 0, ContainerInput::Pickup);
    assert_eq!((g.inv.carried, boxed(&g)[0]), (st("stone", 10), None), "拿起来以后");
    click(&mut g, &mut w, b, 0, ContainerInput::Pickup);
    assert_eq!((boxed(&g)[0], boxed(&g)[1], g.inv.carried), (None, st("stone", 10), None));
}

// game-authority / 容器的点击由动作驱动 / Shift 搬走
#[test]
fn shift_搬走() {
    let (mut g, mut w) = chest(&[(0, st("stone", 10))]);
    let a = num(&g, SlotRef::Box(0));
    click(&mut g, &mut w, a, 0, ContainerInput::QuickMove);
    assert_eq!(bag(&g), vec![st("stone", 10).unwrap()]);
    assert!(boxed(&g).iter().all(|s| s.is_none()), "箱子应空了");
}

// game-authority / 容器的点击由动作驱动 / 拖着平分
#[test]
fn 拖着平分() {
    let (mut g, mut w) = chest(&[]);
    g.inv.carried = st("stone", 10);
    click(&mut g, &mut w, OUTSIDE, 0, ContainerInput::QuickCraft);
    for k in 0..3 {
        let i = num(&g, SlotRef::Box(k));
        click(&mut g, &mut w, i, 1, ContainerInput::QuickCraft);
    }
    assert_eq!(g.inv.carried, st("stone", 10), "没松手之前不动");
    click(&mut g, &mut w, OUTSIDE, 2, ContainerInput::QuickCraft);
    assert_eq!(boxed(&g)[..4], [st("stone", 3), st("stone", 3), st("stone", 3), None]);
    assert_eq!(g.inv.carried, st("stone", 1));
}

// game-authority / 容器的点击由动作驱动 / 编号对不上
#[test]
fn 编号对不上() {
    let (mut g, mut w) = chest(&[(0, st("stone", 10))]);
    let old = g.menu.id;
    let a = num(&g, SlotRef::Box(0));
    g.act(Action::ContainerClose { container_id: old }, &mut w);
    g.open_menu(Menu::Chest(AT, None), world::id_of("chest").unwrap(), &mut w);
    assert_ne!(g.menu.id, old, "前提：重新打开的编号不同");
    for input in [ContainerInput::Pickup, ContainerInput::QuickMove, ContainerInput::Throw] {
        g.act(Action::ContainerClick { container_id: old, slot_num: a, button_num: 0, input }, &mut w);
    }
    assert_eq!((boxed(&g)[0], g.inv.carried, bag(&g)), (st("stone", 10), None, vec![]));
    assert!(g.drops.list.is_empty());
    // 对照：编号对得上的同一个点击有效
    click(&mut g, &mut w, a, 0, ContainerInput::Pickup);
    assert_eq!(g.inv.carried, st("stone", 10));
}

// game-authority / 容器的点击由动作驱动 / 不收的放不进去
#[test]
fn 不收的放不进去() {
    let (mut g, mut w) = open("furnace", Menu::Furnace, &[]);
    g.inv.carried = st("stone", 10);
    let fuel = num(&g, SlotRef::Box(1));
    click(&mut g, &mut w, fuel, 0, ContainerInput::Pickup);
    assert_eq!((boxed(&g)[1], g.inv.carried), (None, st("stone", 10)));
    // 对照：同一格收煤
    g.inv.carried = st("coal", 10);
    click(&mut g, &mut w, fuel, 0, ContainerInput::Pickup);
    assert_eq!((boxed(&g)[1], g.inv.carried), (st("coal", 10), None));
}

// game-authority / 容器的点击由动作驱动 / 合成
#[test]
fn 合成() {
    let (mut g, mut w) = game();
    g.inv.carried = st("oak_log", 1);
    let (grid, out) = (num(&g, SlotRef::Craft(0)), num(&g, SlotRef::Result));
    click(&mut g, &mut w, grid, 0, ContainerInput::Pickup);
    assert_eq!((g.inv.craft[0], g.menu.result), (st("oak_log", 1), st("oak_planks", 4)), "放进去以后结果格当场就有");
    click(&mut g, &mut w, out, 0, ContainerInput::Pickup);
    assert_eq!((g.inv.carried, g.inv.craft[0]), (st("oak_planks", 4), None));
}

// game-authority / 容器的点击由动作驱动 / 关界面
#[test]
fn 关界面() {
    let (mut g, mut w) = game();
    g.inv.carried = st("stone", 10);
    g.inv.craft[0] = st("oak_log", 3);
    g.act(Action::ContainerClose { container_id: 0 }, &mut w);
    assert_eq!((g.inv.carried, g.inv.craft[0]), (None, None));
    let mut got: Vec<(&str, u8)> = bag(&g).iter().map(|s| (s.name(), s.count)).collect();
    got.sort();
    assert_eq!(got, [("oak_log", 3), ("stone", 10)]);
    assert!(g.drops.list.is_empty(), "放得下就不丢");

    // 物品栏满了：丢在地上
    g.inv.items = [st("dirt", 64); 36];
    g.inv.carried = st("stone", 10);
    g.inv.craft[0] = st("oak_log", 3);
    g.act(Action::ContainerClose { container_id: 0 }, &mut w);
    let mut fell: Vec<(&str, u8)> = g.drops.list.iter().map(|d| (d.stack.name(), d.stack.count)).collect();
    fell.sort();
    assert_eq!(fell, [("oak_log", 3), ("stone", 10)]);
}

// game-authority / 容器的点击由动作驱动 / 换快捷栏
#[test]
fn 换快捷栏() {
    let (mut g, mut w) = game();
    g.act(Action::SetCarriedItem { slot: 5 }, &mut w);
    assert_eq!(g.inv.selected, 5);
    for slot in [-1, 9, i16::MAX] {
        g.act(Action::SetCarriedItem { slot }, &mut w);
        assert_eq!(g.inv.selected, 5, "发来 {slot}");
    }
}

/// 物品栏第 0 格放一个背包，开着它的界面。返回第几个背包。
fn pack() -> (Game, Flat, usize) {
    let (mut g, w) = game();
    g.inv.items[0] = st("backpack", 1);
    let (i, _) = g.open_pack(Where::Main(0)).expect("应打开背包");
    (g, w, i)
}

fn on_pack(g: &mut Game, w: &mut Flat, a: PackAct) {
    g.act(Action::Ui(UiAct::Pack(a)), w);
}

// game-authority / 背包界面由动作驱动 / 放进背包
#[test]
fn 放进背包() {
    let (mut g, mut w, i) = pack();
    g.inv.carried = st("stone", 10);
    on_pack(&mut g, &mut w, PackAct::Click(Cell::Pack(0), false));
    assert_eq!(g.lv.backpacks[i].items[0].map(|(s, n)| (s.name(), n)), Some(("stone", 10)));
    assert_eq!(g.inv.carried, None);
}

// game-authority / 背包界面由动作驱动 / 不让拿的升级
#[test]
fn 不让拿的升级() {
    let (mut g, mut w, i) = pack();
    let card = st("stack_upgrade_tier_1", 1);
    g.inv.carried = card;
    on_pack(&mut g, &mut w, PackAct::Click(Cell::Up(0), false));
    assert_eq!((g.lv.backpacks[i].upgrades[0].map(|s| s.id), g.inv.carried), (card.map(|s| s.id), None), "前提：升级装上了");
    let stone = st("stone", 1).unwrap();
    let full = g.lv.backpacks[i].stack_limit(stone.id);
    assert!(full > 64, "前提：装了堆叠升级一格超过一组");
    g.lv.backpacks[i].items[0] = Some((stone, full));
    g.ui_out.clear();
    on_pack(&mut g, &mut w, PackAct::Click(Cell::Up(0), false));
    assert_eq!((g.lv.backpacks[i].upgrades[0].map(|s| s.id), g.inv.carried), (card.map(|s| s.id), None), "升级还在原处");
    assert!(matches!(g.ui_out[..], [UiOut::Upgrade(Err(_))]), "应给出一条拒绝的提示：{:?}", g.ui_out);
}

// 拖着分东西时按下的那一格放着别的：原来会被直接盖掉，东西没了
#[test]
fn 拖着分不盖掉别的东西() {
    let (mut g, mut w, i) = pack();
    let whole = g.inv.items[0];
    g.inv.items[1] = st("dirt", 7);
    g.lv.backpacks[i].items[0] = Some((st("sand", 1).unwrap(), 9));
    g.inv.carried = st("stone", 10);
    // 第一格依次是：物品栏里放着泥土的、背包里放着沙子的、开着的背包自己那格
    for first in [Cell::Inv(1), Cell::Pack(0), Cell::Inv(0)] {
        on_pack(&mut g, &mut w, PackAct::Spread(0, vec![first, Cell::Inv(5), Cell::Inv(6)]));
        assert_eq!((g.inv.items[0], g.inv.items[1]), (whole, st("dirt", 7)), "从 {first:?} 拖起");
        assert_eq!(g.lv.backpacks[i].items[0].map(|(s, n)| (s.name(), n)), Some(("sand", 9)), "从 {first:?} 拖起");
        assert_eq!((g.inv.items[5], g.inv.items[6], g.inv.carried), (st("stone", 5), st("stone", 5), None), "从 {first:?} 拖起，放得下的两格平分");
        (g.inv.items[5], g.inv.items[6], g.inv.carried) = (None, None, st("stone", 10));
    }
}

// 不是燃料的不往炉子里添
#[test]
fn 添燃料只收燃料() {
    let (mut g, mut w) = open("furnace", Menu::Furnace, &[]);
    (g.inv.items[0], g.inv.items[1]) = (st("stone", 3), st("coal", 3));
    let add = |name: &str| Action::Ui(UiAct::Fuel { item: st(name, 1).unwrap().id, max: true });
    g.act(add("stone"), &mut w);
    assert_eq!((boxed(&g)[1], g.inv.items[0]), (None, st("stone", 3)));
    g.act(add("coal"), &mut w);
    assert_eq!((boxed(&g)[1], g.inv.items[1]), (st("coal", 3), None));
}

// game-authority / 其余界面经过渡动作 / 机器的按钮
#[test]
fn 机器的按钮() {
    let (mut g, mut w) = game();
    let id = world::id_of("workbench").unwrap();
    w.apply(&[(AT.to_array(), id)]);
    // 工作站的配方编号从 1 起
    let r = &sim::rules::rules().workbench[0];
    for (k, (ids, n)) in r.need.iter().enumerate() {
        g.inv.items[k] = Stack::new(ids[0], 1).with(*n);
    }
    g.open_menu(Menu::Device(AT), id, &mut w);
    g.act(Action::Ui(UiAct::Home(ui::Do::Pick(AT, 1))), &mut w);
    g.lv.entities.get_mut(&AT).unwrap().home().powered = true;
    assert_eq!((g.inv.carried, bag(&g).len()), (None, r.need.len()), "前提：只选配方不动材料");
    g.act(Action::Ui(UiAct::Home(ui::Do::Make(AT, false))), &mut w);
    assert_eq!(g.inv.carried, Some(r.out), "成品在手上");
    assert_eq!(bag(&g), vec![], "材料扣掉了");
}

// game-authority / 其余界面经过渡动作 / 告示牌
#[test]
fn 告示牌() {
    let (mut g, mut w) = game();
    w.apply(&[(AT.to_array(), world::id_of("oak_sign").unwrap())]);
    let text = ["一", "二", "", "四"].map(String::from);
    g.act(Action::Ui(UiAct::Sign { pos: AT, back: false, lines: text.clone() }), &mut w);
    let sign = g.lv.entities[&AT].sign.as_ref().expect("应有告示牌的数据");
    assert_eq!(sign.text[0], text);
}

// 丢手上的、主副手交换（PlayerAction 的 DROP_ITEM、DROP_ALL_ITEMS、SWAP_ITEM_WITH_OFFHAND）
#[test]
fn 丢和换手() {
    let (mut g, mut w) = game();
    (g.inv.items[2], g.inv.offhand, g.inv.selected) = (st("stone", 10), st("dirt", 4), 2);
    let act = |action| Action::PlayerAction { action, pos: IVec3::ZERO, direction: IVec3::ZERO };
    let dropped = |g: &Game| g.drops.list.iter().map(|d| (d.stack.name(), d.stack.count)).collect::<Vec<_>>();
    g.act(act(PlayerAct::DropItem), &mut w);
    assert_eq!((g.inv.items[2], dropped(&g)), (st("stone", 9), vec![("stone", 1)]));
    g.act(act(PlayerAct::SwapItemWithOffhand), &mut w);
    assert_eq!((g.inv.items[2], g.inv.offhand), (st("dirt", 4), st("stone", 9)));
    g.act(act(PlayerAct::DropAllItems), &mut w);
    assert_eq!((g.inv.items[2], dropped(&g)), (None, vec![("stone", 1), ("dirt", 4)]));
    g.act(act(PlayerAct::DropItem), &mut w);
    assert_eq!(dropped(&g).len(), 2, "手上空着不丢");
}

// game-authority / 其余界面经过渡动作：规则还在 `client` 的老界面改一份副本，变了的格子才发过来
#[test]
fn 老界面改哪几格就换哪几格() {
    let (mut g, mut w) = game();
    g.inv.items[1] = st("stone", 10);
    Port::new(&mut g, &mut w).slots(|inv| {
        inv.items[1] = None;
        (inv.offhand, inv.carried) = (st("dirt", 1), st("sand", 2));
        inv.armor[3] = st("bread", 1);
    });
    assert_eq!((g.inv.items[1], g.inv.offhand, g.inv.carried, g.inv.armor[3]), (None, st("dirt", 1), st("sand", 2), st("bread", 1)));
    // 编号超出去的不理
    g.act(Action::Ui(UiAct::Slots(vec![(Place::Item(999), st("dirt", 1)), (Place::Armor(9), st("dirt", 1)), (Place::Curio(999), st("dirt", 1))])), &mut w);
    assert_eq!(bag(&g), vec![]);
    g.act(Action::Ui(UiAct::PutBack), &mut w);
    assert_eq!((g.inv.carried, bag(&g)), (None, vec![st("sand", 2).unwrap()]), "手上的放回物品栏");
}

// 界面关掉时手上的放不下：丢在地上，不能没了
#[test]
fn 放不回去的丢在地上() {
    let (mut g, mut w) = game();
    g.inv.items.fill(st("dirt", 64));
    g.inv.carried = st("sand", 2);
    g.act(Action::Ui(UiAct::PutBack), &mut w);
    assert_eq!((g.inv.carried, g.drops.list.iter().map(|d| d.stack).collect::<Vec<_>>()), (None, vec![st("sand", 2).unwrap()]));
}
