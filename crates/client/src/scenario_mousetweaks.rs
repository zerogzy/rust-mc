//! 场景测试：能力 `mousetweaks`（openspec 变更 mod-client-ui，design.md D10、D12）。
//!
//! 手势的结果取决于真实的点格子逻辑，所以放在客户端里测：模组列表给 `[mousetweaks]`（"不装时"的场景给 `[incontrol]`），
//! 用合成的鼠标事件走 design.md D5 的分发函数 [`dispatch`]。
//!
//! 约定：
//! - 规格里"第 n 格"是玩家物品栏的第 n 格（`SlotRef::Inv(n)`），"合成格的第一格"是 `SlotRef::Craft(0)`，"结果格"是 `SlotRef::Result`。
//! - "划到某格"是把鼠标位置换成那一格的中心再发 `MouseIn::Move`；按着 Shift 时按下、移动都给 `shift = true`。
//! - 滚轮一格发一次 `MouseIn::Wheel(±1.0)`（往上滚为正）："往下滚 2 格"是 `Wheel(-1.0)` 发两次，和窗口里一格滚轮来一个事件一样。
//! - 物品栏界面是生存模式的（`creative` 为假）。

use crate::gui::Gui;
use crate::testkit::with_inv;
use crate::gui::modscreen::{ModScreen, MouseIn, dispatch};
use crate::gui::screen::{Screen, SlotRef, Tab};
use crate::inventory::Inventory;
use modapi::client::{ClientContent, ContainerScreen};
use sim::item::{Slot, Stack};
use std::sync::Arc;

/// 界面大小（GUI 像素），开界面和 `Gui::size` 都用它。
const UI: (f32, f32) = (640.0, 360.0);

/// 只装 `ids` 这几个模组建事件总线（照 `modapi::build`，不装全局注册表）。
fn hooks_with(ids: &[&str]) -> Arc<modapi::Hooks> {
    let mods = modlist::selected(Some(ids)).unwrap_or_else(|e| panic!("模组列表里应有 {ids:?}：{e}"));
    assert_eq!(mods.iter().map(|m| m.id).collect::<Vec<_>>(), ids, "前提：模组列表只有 {ids:?}");
    Arc::new(modapi::build(&mods, &modapi::Env::default()).unwrap_or_else(|e| panic!("只装 {ids:?} 时应启动成功：{e}")))
}

/// `n` 个某物品；名字不存在时直接失败。
fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

/// 开着的生存物品栏界面、空物品栏，加上建好的事件总线。
struct Rig {
    hooks: Arc<modapi::Hooks>,
    g: Gui,
    sc: Screen,
    inv: Inventory,
}

impl Rig {
    fn new(ids: &[&str]) -> Self {
        let hooks = hooks_with(ids);
        let mut g = Gui::new(None, None, "en_us");
        g.size = UI;
        let sc = Screen::open(false, Tab::Inventory, UI, &[[false; 2]; 4]);
        Self { hooks, g, sc, inv: Inventory::default() }
    }

    /// 界面里的格子编号。
    fn slot(&self, r: SlotRef) -> usize {
        self.sc.test_slot_of(r).unwrap_or_else(|| panic!("物品栏界面里应有 {r:?}"))
    }

    /// 一次鼠标输入，位置在 `r` 那一格的中心。
    fn send(&mut self, r: SlotRef, shift: bool, input: MouseIn) {
        let (x, y) = self.sc.test_slot_center(self.slot(r));
        let Self { hooks, g, sc, inv } = self;
        with_inv(sc, inv, |sc, port| dispatch(ClientContent::of(hooks), sc, g, port, x, y, shift, input));
    }

    fn down(&mut self, r: SlotRef, button: u8, shift: bool) {
        self.send(r, shift, MouseIn::Down(button));
    }

    /// 按下以后开始拖：真实的鼠标是连续移动的，离开按下的那一格之前先在那一格里动一下（窗口照样发移动事件）。
    /// 原版 `AbstractContainerScreen` 的右键平分只在拖动事件里把鼠标下面的格子记进去，按下的那一格也是这样记上的。
    fn down_and_start_drag(&mut self, r: SlotRef, button: u8, shift: bool) {
        self.down(r, button, shift);
        self.drag_to(r, shift);
    }

    /// 按着键划到 `r` 那一格。
    fn drag_to(&mut self, r: SlotRef, shift: bool) {
        self.send(r, shift, MouseIn::Move);
    }

    fn up(&mut self, r: SlotRef, button: u8, shift: bool) {
        self.send(r, shift, MouseIn::Up(button));
    }

    /// 鼠标指着 `r`，滚 `notches` 格（正的往上），一格一个事件。
    fn wheel(&mut self, r: SlotRef, notches: i32) {
        let dy = if notches > 0 { 1.0 } else { -1.0 };
        for _ in 0..notches.unsigned_abs() {
            self.send(r, false, MouseIn::Wheel(dy));
        }
    }

    /// `r` 那一格里的东西（经容器界面接口读）。
    fn stack(&mut self, r: SlotRef) -> Slot {
        let i = self.slot(r);
        with_inv(&mut self.sc, &mut self.inv, |sc, port| ModScreen { sc, port }.stack(i))
    }

    /// 2×2 合成格的 4 格。
    fn craft(&mut self) -> [Slot; 4] {
        [0, 1, 2, 3].map(|k| self.stack(SlotRef::Craft(k)))
    }

    /// 像玩家那样把 `s` 放进合成格的第 `k` 格：拿在手上左键点那一格，放完手上应是空的。
    fn put_in_craft(&mut self, k: usize, s: Slot) {
        assert_eq!(self.inv.carried, None, "前提：放之前手上是空的");
        self.inv.carried = s.clone();
        self.down(SlotRef::Craft(k), 0, false);
        self.up(SlotRef::Craft(k), 0, false);
        assert_eq!(self.inv.carried, None, "前提：放进合成格第 {k} 格以后手上是空的");
        assert_eq!(self.stack(SlotRef::Craft(k)), s, "前提：合成格第 {k} 格里是放进去的东西");
        // 主循环每帧调 `update` 重算结果格
        with_inv(&mut self.sc, &mut self.inv, |sc, port| sc.update(&self.g, port));
    }
}

/// 物品栏 `range` 这些格里某物品一共有几个。
fn count_in(inv: &Inventory, range: std::ops::Range<usize>, name: &str) -> u32 {
    inv.items[range].iter().flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
}

// ---------------- Mouse Tweaks 在模组列表里 ----------------

/// mousetweaks / Mouse Tweaks 在模组列表里 / 没有 jar 也能启动
/// mousetweaks 不读 jar；`Env::default()` 不带任何模组 jar，所以这里就是"`run/mods/` 里没有它的 jar"。
#[test]
fn starts_without_jar() {
    let mods = modlist::selected(Some(&["mousetweaks"])).unwrap_or_else(|e| panic!("模组列表里应有 mousetweaks：{e}"));
    assert_eq!(mods.iter().map(|m| m.id).collect::<Vec<_>>(), ["mousetweaks"], "前提：只装 mousetweaks");
    let hooks = modapi::build(&mods, &modapi::Env::default());
    assert!(hooks.is_ok(), "只装 mousetweaks、没有 jar 时应启动成功、没有报错：{:?}", hooks.err());
    let hooks = hooks.unwrap();
    assert!(ClientContent::of(&hooks).has_mouse_handlers(), "装了 mousetweaks，事件总线里应有容器界面的鼠标处理器");
}

// ---------------- 右键拖着放 ----------------

/// mousetweaks / 右键拖着放 / 划过三格再回头
#[test]
fn rmb_drag_three_and_back() {
    let mut r = Rig::new(&["mousetweaks"]);
    r.inv.carried = st("stone", 9);
    assert!([9, 10, 11].iter().all(|&k| r.inv.items[k].is_none()), "前提：第 9、10、11 格是空的");
    r.down_and_start_drag(SlotRef::Inv(9), 1, false);
    r.drag_to(SlotRef::Inv(10), false);
    r.drag_to(SlotRef::Inv(11), false);
    r.drag_to(SlotRef::Inv(10), false);
    r.up(SlotRef::Inv(10), 1, false);
    assert_eq!([9, 10, 11].map(|k| r.inv.items[k].clone()), [st("stone", 1), st("stone", 2), st("stone", 1)], "第 9、10、11 格依次有 1、2、1 个石头");
    assert_eq!(r.inv.carried, st("stone", 5), "手上剩 5 个石头");
}

/// mousetweaks / 右键拖着放 / 没离开按下的那一格
#[test]
fn rmb_click_without_leaving() {
    let mut r = Rig::new(&["mousetweaks"]);
    r.inv.carried = st("stone", 9);
    assert_eq!(r.inv.items[9], None, "前提：第 9 格是空的");
    r.down(SlotRef::Inv(9), 1, false);
    r.up(SlotRef::Inv(9), 1, false);
    assert_eq!(r.inv.items[9], st("stone", 1), "第 9 格有 1 个石头");
    assert_eq!(r.inv.carried, st("stone", 8), "手上剩 8 个石头");
}

/// mousetweaks / 右键拖着放 / 跳过放了别的物品的格子
/// 规格只说划到第 11 格以后的结果，没有说松开，这里不松开。
#[test]
fn rmb_drag_skips_other_item() {
    let mut r = Rig::new(&["mousetweaks"]);
    r.inv.carried = st("stone", 9);
    r.inv.items[10] = st("dirt", 3);
    assert!(r.inv.items[9].is_none() && r.inv.items[11].is_none(), "前提：第 9、11 格是空的");
    r.down_and_start_drag(SlotRef::Inv(9), 1, false);
    r.drag_to(SlotRef::Inv(10), false);
    r.drag_to(SlotRef::Inv(11), false);
    assert_eq!(r.inv.items[9], st("stone", 1), "第 9 格有 1 个石头");
    assert_eq!(r.inv.items[11], st("stone", 1), "第 11 格有 1 个石头");
    assert_eq!(r.inv.items[10], st("dirt", 3), "第 10 格还是 3 个泥土");
    assert_eq!(r.inv.carried, st("stone", 7), "手上剩 7 个石头");
}

// ---------------- 左键拖着收和挪 ----------------

/// mousetweaks / 左键拖着收和挪 / 把同一种的收到手上
#[test]
fn lmb_drag_collects_same() {
    let mut r = Rig::new(&["mousetweaks"]);
    (r.inv.items[9], r.inv.items[10], r.inv.items[11]) = (st("stone", 4), st("stone", 2), st("stone", 1));
    assert_eq!(r.inv.carried, None, "前提：手上是空的");
    r.down(SlotRef::Inv(9), 0, false);
    assert_eq!(r.inv.carried, st("stone", 4), "前提：在第 9 格按下左键拿起 4 个");
    r.drag_to(SlotRef::Inv(9), false);
    r.drag_to(SlotRef::Inv(10), false);
    r.drag_to(SlotRef::Inv(11), false);
    r.up(SlotRef::Inv(11), 0, false);
    assert_eq!(r.inv.carried, st("stone", 7), "手上有 7 个石头");
    assert!([9, 10, 11].iter().all(|&k| r.inv.items[k].is_none()), "第 9、10、11 格都是空的：{:?}", &r.inv.items[9..12]);
}

/// mousetweaks / 左键拖着收和挪 / 不是同一种的不收
/// 规格只说划到第 10 格以后的结果，没有说松开，这里不松开。
#[test]
fn lmb_drag_skips_other_item() {
    let mut r = Rig::new(&["mousetweaks"]);
    (r.inv.items[9], r.inv.items[10]) = (st("stone", 4), st("dirt", 2));
    assert_eq!(r.inv.carried, None, "前提：手上是空的");
    r.down_and_start_drag(SlotRef::Inv(9), 0, false);
    r.drag_to(SlotRef::Inv(10), false);
    assert_eq!(r.inv.carried, st("stone", 4), "手上有 4 个石头");
    assert_eq!(r.inv.items[10], st("dirt", 2), "第 10 格还是 2 个泥土");
}

/// mousetweaks / 左键拖着收和挪 / 按着 Shift 划过的都挪走
#[test]
fn lmb_shift_drag_moves_all() {
    let mut r = Rig::new(&["mousetweaks"]);
    (r.inv.items[12], r.inv.items[13]) = (st("dirt", 4), st("sand", 5));
    assert_eq!(r.inv.carried, None, "前提：手上是空的");
    assert!(r.inv.items[..9].iter().all(|s| s.is_none()), "前提：快捷栏是空的");
    r.down_and_start_drag(SlotRef::Inv(12), 0, true);
    r.drag_to(SlotRef::Inv(13), true);
    assert!(r.inv.items[12].is_none() && r.inv.items[13].is_none(), "第 12、13 格都空了：{:?}", &r.inv.items[12..14]);
    assert_eq!(count_in(&r.inv, 0..9, "dirt"), 4, "快捷栏里有 4 个泥土：{:?}", &r.inv.items[..9]);
    assert_eq!(count_in(&r.inv, 0..9, "sand"), 5, "快捷栏里有 5 个沙子：{:?}", &r.inv.items[..9]);
}

// ---------------- 滚轮挪物品 ----------------

/// "往下推出去"的操作：第 0 格 3 个橡木木板、合成格空，指着第 0 格往下滚 2 格。
fn push_two_planks(r: &mut Rig) {
    r.inv.items[0] = st("oak_planks", 3);
    assert!(r.craft().iter().all(|s| s.is_none()), "前提：合成格是空的");
    r.wheel(SlotRef::Inv(0), -2);
}

/// mousetweaks / 滚轮挪物品 / 往下推出去
#[test]
fn wheel_down_pushes_out() {
    let mut r = Rig::new(&["mousetweaks"]);
    push_two_planks(&mut r);
    assert_eq!(r.inv.items[0], st("oak_planks", 1), "第 0 格剩 1 个");
    assert_eq!(r.stack(SlotRef::Craft(0)), st("oak_planks", 2), "合成格的第一格有 2 个橡木木板");
}

/// mousetweaks / 滚轮挪物品 / 往上拉回来
/// "接着上一个场景"：先做一遍"往下推出去"并断言它的结果作为前提。
#[test]
fn wheel_up_pulls_back() {
    let mut r = Rig::new(&["mousetweaks"]);
    push_two_planks(&mut r);
    assert_eq!(r.inv.items[0], st("oak_planks", 1), "前提：第 0 格剩 1 个");
    assert_eq!(r.stack(SlotRef::Craft(0)), st("oak_planks", 2), "前提：合成格的第一格有 2 个橡木木板");
    r.wheel(SlotRef::Inv(0), 1);
    assert_eq!(r.inv.items[0], st("oak_planks", 2), "第 0 格有 2 个");
    assert_eq!(r.stack(SlotRef::Craft(0)), st("oak_planks", 1), "合成格的第一格有 1 个");
}

/// mousetweaks / 滚轮挪物品 / 在结果格上滚
#[test]
fn wheel_down_on_result() {
    let mut r = Rig::new(&["mousetweaks"]);
    r.put_in_craft(0, st("oak_log", 1));
    assert_eq!(r.stack(SlotRef::Result), st("oak_planks", 4), "前提：结果是 4 个橡木木板");
    assert!(r.inv.items.iter().all(|s| s.is_none()), "前提：玩家物品栏是空的");
    r.wheel(SlotRef::Result, -1);
    assert_eq!(count_in(&r.inv, 0..36, "oak_planks"), 4, "玩家物品栏里有 4 个橡木木板：{:?}", r.inv.items);
    assert!(r.craft().iter().all(|s| s.is_none()), "合成格空了：{:?}", r.craft());
}

/// mousetweaks / 滚轮挪物品 / 另一边放不下就不推
/// "4 格各放着 1 个不同的别的物品"取石头、泥土、沙子、圆石（2×2 摆这四样不成配方）。
#[test]
fn wheel_down_no_room() {
    let mut r = Rig::new(&["mousetweaks"]);
    let others = [st("stone", 1), st("dirt", 1), st("sand", 1), st("cobblestone", 1)];
    for (k, s) in others.clone().into_iter().enumerate() {
        r.put_in_craft(k, s);
    }
    assert_eq!(r.craft(), others, "前提：合成格的 4 格各有 1 个不同的物品");
    r.inv.items[0] = st("oak_planks", 3);
    r.wheel(SlotRef::Inv(0), -1);
    assert_eq!(r.inv.items[0], st("oak_planks", 3), "第 0 格还是 3 个");
}

// ---------------- 不装时手势不生效 ----------------

/// mousetweaks / 不装时手势不生效 / 右键拖是原版的平分
#[test]
fn vanilla_rmb_drag_splits() {
    let mut r = Rig::new(&["incontrol"]);
    r.inv.carried = st("stone", 9);
    assert!([9, 10, 11].iter().all(|&k| r.inv.items[k].is_none()), "前提：第 9、10、11 格是空的");
    r.down_and_start_drag(SlotRef::Inv(9), 1, false);
    r.drag_to(SlotRef::Inv(10), false);
    r.drag_to(SlotRef::Inv(11), false);
    r.drag_to(SlotRef::Inv(10), false);
    assert!([9, 10, 11].iter().all(|&k| r.inv.items[k].is_none()), "松开之前这三格都是空的：{:?}", &r.inv.items[9..12]);
    r.up(SlotRef::Inv(10), 1, false);
    assert_eq!([9, 10, 11].map(|k| r.inv.items[k].clone()), std::array::from_fn::<_, 3, _>(|_| st("stone", 1)), "松开以后三格各有 1 个石头");
    assert_eq!(r.inv.carried, st("stone", 6), "手上剩 6 个石头");
}

/// mousetweaks / 不装时手势不生效 / 滚轮不挪物品
#[test]
fn vanilla_wheel_moves_nothing() {
    let mut r = Rig::new(&["incontrol"]);
    r.inv.items[0] = st("oak_planks", 3);
    assert!(r.craft().iter().all(|s| s.is_none()), "前提：合成格是空的");
    r.wheel(SlotRef::Inv(0), -2);
    assert_eq!(r.inv.items[0], st("oak_planks", 3), "第 0 格还是 3 个");
    assert!(r.craft().iter().all(|s| s.is_none()), "合成格是空的：{:?}", r.craft());
}
