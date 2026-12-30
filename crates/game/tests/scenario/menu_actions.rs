//! 场景测试：容器和界面由动作驱动，只用权威 crate（openspec 变更 menu-actions，`specs/game-authority/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::access::EditWorld;
use game::menu::{ContainerInput, OUTSIDE, SlotRef, UiAct};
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
    for (i, s) in items.iter().cloned() {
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
    g.inv.items.iter().flatten().cloned().collect()
}

// game-authority / 容器的点击由动作驱动 / 拿起和放下
#[test]
fn 拿起和放下() {
    let (mut g, mut w) = chest(&[(0, st("stone", 10))]);
    let (a, b) = (num(&g, SlotRef::Box(0)), num(&g, SlotRef::Box(1)));
    click(&mut g, &mut w, a, 0, ContainerInput::Pickup);
    assert_eq!((g.inv.carried.clone(), boxed(&g)[0].clone()), (st("stone", 10), None), "拿起来以后");
    click(&mut g, &mut w, b, 0, ContainerInput::Pickup);
    assert_eq!((boxed(&g)[0].clone(), boxed(&g)[1].clone(), g.inv.carried), (None, st("stone", 10), None));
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

/// 正拖着的时候点别的，只是不拖了，那一下不算（`AbstractContainerMenu.doClick` 里 `quickcraftStatus != 0`）。
#[test]
fn 拖着时点别的只取消() {
    use ContainerInput::*;
    for (what, slot, button, input) in [("左键", 2, 0, Pickup), ("右键", 2, 1, Pickup), ("点窗外", OUTSIDE, 0, Pickup), ("哪一格也不是", -1, 0, Pickup), ("Shift", 2, 0, QuickMove), ("数字键", 2, 0, Swap), ("丢弃键", 2, 1, Throw), ("双击", 2, 0, PickupAll)] {
        let (mut g, mut w) = chest(&[(2, st("dirt", 3))]);
        g.inv.carried = st("stone", 10);
        click(&mut g, &mut w, OUTSIDE, 0, QuickCraft);
        click(&mut g, &mut w, 0, 1, QuickCraft);
        click(&mut g, &mut w, 1, 1, QuickCraft);
        let same = |g: &Game| boxed(g)[..3] == [None, None, st("dirt", 3)] && g.inv.carried == st("stone", 10) && bag(g).is_empty();
        click(&mut g, &mut w, slot, button, input);
        assert!(same(&g), "{what}：这一下不算");
        // 已经不拖了：松手什么也不放
        click(&mut g, &mut w, OUTSIDE, 2, QuickCraft);
        assert!(same(&g), "{what}：松手也不算");
        // 再点一下就算了
        click(&mut g, &mut w, 0, 0, Pickup);
        assert_eq!((boxed(&g)[0].clone(), g.inv.carried), (st("stone", 10), None), "{what}：以后照常");
    }
}

/// 拖到一半又来一个开头：两个都不算（`doClick` 里 `expectedStatus != quickcraftStatus`）。
#[test]
fn 拖着时又开始拖() {
    let (mut g, mut w) = chest(&[]);
    g.inv.carried = st("stone", 10);
    for (slot, step) in [(OUTSIDE, 0), (0, 1), (OUTSIDE, 0), (1, 1), (OUTSIDE, 2)] {
        click(&mut g, &mut w, slot, step, ContainerInput::QuickCraft);
    }
    assert!(boxed(&g).iter().all(Option::is_none));
    assert_eq!(g.inv.carried, st("stone", 10));
}

/// 只拖了一格、松手时手上已经空了：不把那一格拿起来（`doClick` 里先看 `getCarried().isEmpty()`）。
#[test]
fn 空着手松开只拖了一格的() {
    let (mut g, mut w) = chest(&[(0, st("stone", 5))]);
    g.inv.carried = st("stone", 1);
    click(&mut g, &mut w, OUTSIDE, 0, ContainerInput::QuickCraft);
    click(&mut g, &mut w, 0, 1, ContainerInput::QuickCraft);
    g.inv.carried = None;
    click(&mut g, &mut w, OUTSIDE, 2, ContainerInput::QuickCraft);
    assert_eq!((boxed(&g)[0].clone(), g.inv.carried), (st("stone", 5), None));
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
    assert_eq!((boxed(&g)[0].clone(), g.inv.carried.clone(), bag(&g)), (st("stone", 10), None, vec![]));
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
    assert_eq!((boxed(&g)[1].clone(), g.inv.carried), (None, st("stone", 10)));
    // 对照：同一格收煤
    g.inv.carried = st("coal", 10);
    click(&mut g, &mut w, fuel, 0, ContainerInput::Pickup);
    assert_eq!((boxed(&g)[1].clone(), g.inv.carried), (st("coal", 10), None));
}

// game-authority / 容器的点击由动作驱动 / 合成
#[test]
fn 合成() {
    let (mut g, mut w) = game();
    g.inv.carried = st("oak_log", 1);
    let (grid, out) = (num(&g, SlotRef::Craft(0)), num(&g, SlotRef::Result));
    click(&mut g, &mut w, grid, 0, ContainerInput::Pickup);
    assert_eq!((g.inv.craft[0].clone(), g.menu.result.clone()), (st("oak_log", 1), st("oak_planks", 4)), "放进去以后结果格当场就有");
    click(&mut g, &mut w, out, 0, ContainerInput::Pickup);
    assert_eq!((g.inv.carried, g.inv.craft[0].clone()), (st("oak_planks", 4), None));
}

// 在工作台的结果格上按丢弃键：不按 Ctrl 丢一份，按着 Ctrl 一直丢到出不来同一种东西
//（26.3 `AbstractContainerMenu.doClick` 的 THROW：`buttonNum` 是 1 时，结果还是同一种就接着拿、接着丢）
#[test]
fn 从工作台的结果格丢() {
    // 木棍要上下两块木板，出 4 根；上面 3 块、下面 2 块，够做两份
    for (ctrl, fell, left) in [(0, vec![st("stick", 4)], [st("oak_planks", 2), st("oak_planks", 1)]), (1, vec![st("stick", 4); 2], [st("oak_planks", 1), None])] {
        let (mut g, mut w) = open("crafting_table", Menu::Craft, &[]);
        for (cell, n) in [(0, 3), (3, 2)] {
            g.inv.carried = st("oak_planks", n);
            let i = num(&g, SlotRef::Craft(cell));
            click(&mut g, &mut w, i, 0, ContainerInput::Pickup);
        }
        assert_eq!((g.menu.result.clone(), g.inv.carried.clone()), (st("stick", 4), None), "前提：原料摆好了，鼠标空着");
        assert!(g.drops.list.is_empty(), "前提：地上没有东西");
        let out = num(&g, SlotRef::Result);
        click(&mut g, &mut w, out, ctrl, ContainerInput::Throw);
        assert_eq!(g.drops.list.iter().map(|d| Some(d.stack.clone())).collect::<Vec<_>>(), fell, "按键 {ctrl}：丢出去的");
        assert_eq!([g.inv.craft[0].clone(), g.inv.craft[3].clone()], left, "按键 {ctrl}：剩下的原料");
        // 剩下的一块木板能做 1 个按钮：结果换成了另一种，不接着丢（上面丢出去的只有木棍）
        assert_eq!(g.menu.result, if ctrl == 0 { st("stick", 4) } else { st("oak_button", 1) }, "按键 {ctrl}：结果格");
        assert_eq!((g.inv.carried.clone(), bag(&g)), (None, vec![]), "按键 {ctrl}：没有进物品栏");
    }
}

// game-authority / 容器的点击由动作驱动 / 关界面
#[test]
fn 关界面() {
    let (mut g, mut w) = game();
    g.inv.carried = st("stone", 10);
    g.inv.craft[0] = st("oak_log", 3);
    g.act(Action::ContainerClose { container_id: 0 }, &mut w);
    assert_eq!((g.inv.carried.clone(), g.inv.craft[0].clone()), (None, None));
    let mut got: Vec<(&str, u8)> = bag(&g).iter().map(|s| (s.name(), s.count)).collect();
    got.sort();
    assert_eq!(got, [("oak_log", 3), ("stone", 10)]);
    assert!(g.drops.list.is_empty(), "放得下就不丢");

    // 物品栏满了：丢在地上
    g.inv.items = std::array::from_fn::<_, 36, _>(|_| st("dirt", 64));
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

// 不是燃料的不往炉子里添
#[test]
fn 添燃料只收燃料() {
    let (mut g, mut w) = open("furnace", Menu::Furnace, &[]);
    (g.inv.items[0], g.inv.items[1]) = (st("stone", 3), st("coal", 3));
    let add = |name: &str| Action::Ui(UiAct::Fuel { item: st(name, 1).unwrap().id, max: true });
    g.act(add("stone"), &mut w);
    assert_eq!((boxed(&g)[1].clone(), g.inv.items[0].clone()), (None, st("stone", 3)));
    g.act(add("coal"), &mut w);
    assert_eq!((boxed(&g)[1].clone(), g.inv.items[1].clone()), (st("coal", 3), None));
}

// game-authority / 其余界面经过渡动作 / 机器的按钮
#[test]
fn 机器的按钮() {
    let (mut g, mut w) = game();
    let id = world::id_of("item_batcher").unwrap();
    w.apply(&[(AT.to_array(), id)]);
    g.open_menu(Menu::Device(AT), id, &mut w);
    let mode = |g: &Game| g.lv.entities[&AT].tech.as_ref().map_or(0, |t| t.v[0]);
    assert_eq!(mode(&g), 0, "前提：全部满足才送");
    for (single, want) in [(true, 1), (false, 0)] {
        g.act(Action::Ui(UiAct::Home(ui::Do::IeBatcherMode(AT, single))), &mut w);
        assert_eq!(mode(&g), want);
    }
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
    assert_eq!((g.inv.items[2].clone(), dropped(&g)), (st("stone", 9), vec![("stone", 1)]));
    g.act(act(PlayerAct::SwapItemWithOffhand), &mut w);
    assert_eq!((g.inv.items[2].clone(), g.inv.offhand.clone()), (st("dirt", 4), st("stone", 9)));
    g.act(act(PlayerAct::DropAllItems), &mut w);
    assert_eq!((g.inv.items[2].clone(), dropped(&g)), (None, vec![("stone", 1), ("dirt", 4)]));
    g.act(act(PlayerAct::DropItem), &mut w);
    assert_eq!(dropped(&g).len(), 2, "手上空着不丢");
}

// 界面关掉时手上的放回物品栏
#[test]
fn 手上的放回物品栏() {
    let (mut g, mut w) = game();
    g.inv.carried = st("sand", 2);
    g.act(Action::Ui(UiAct::PutBack), &mut w);
    assert_eq!((g.inv.carried.clone(), bag(&g)), (None, vec![st("sand", 2).unwrap()]));
}

// 界面关掉时手上的放不下：丢在地上，不能没了
#[test]
fn 放不回去的丢在地上() {
    let (mut g, mut w) = game();
    g.inv.items.fill(st("dirt", 64));
    g.inv.carried = st("sand", 2);
    g.act(Action::Ui(UiAct::PutBack), &mut w);
    assert_eq!((g.inv.carried, g.drops.list.iter().map(|d| d.stack.clone()).collect::<Vec<_>>()), (None, vec![st("sand", 2).unwrap()]));
}
