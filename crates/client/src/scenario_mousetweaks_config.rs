//! 场景测试：Mouse Tweaks 的配置（openspec 变更 mod-config-commands，`specs/mod-config/spec.md`「Mouse Tweaks 的配置」）。
//!
//! 配置的效果要看真实的点格子逻辑，所以放在客户端里测：开真的箱子界面，合成的鼠标事件走 [`dispatch`]，和窗口里一样。
//! 改配置就是加载之前往临时目录里写好 `MouseTweaks.cfg`，再调 `Hooks::load_configs`；不碰 `run/`。
//!
//! 约定：
//! - 界面是一个 27 格的箱子，"箱子里的第 n 格"是 `SlotRef::Box(n)`，玩家物品栏的第 n 格是 `SlotRef::Inv(n)`。
//! - 滚一下发一次 `MouseIn::Wheel(±1.0)`，往上滚为正。
//! - 效果类的场景都有默认配置的对照，两边的格子内容和操作一样，只有配置文件不同。
//! - 注释里写「补充」的不是规格场景，守的是需求里「每项 SHALL 控制对应的操作」；预期照 Mouse Tweaks 2.31 jar 的字节码
//!   （`Main.onMouseDrag`、`onMouseScrolled`、`otherInventoryIsAbove`、`findPullSlot`，`Config.read`，各枚举的 `fromId`）。

use crate::gui::Gui;
use crate::testkit::with_port;
use crate::gui::modscreen::{ModScreen, MouseIn, dispatch};
use crate::gui::screen::{Screen, SlotRef};
use crate::inventory::Inventory;
use modapi::client::{ClientContent, ContainerScreen, MouseScrollEvent};
use modtest::ConfigDir;
use sim::item::{Slot, Stack};

/// 界面大小（GUI 像素），开界面和 `Gui::size` 都用它。
const UI: (f32, f32) = (640.0, 360.0);

/// 配置文件名。
const CFG: &str = "MouseTweaks.cfg";

/// 规格里的 8 行默认值。
const DEFAULTS: [&str; 8] = ["RMBTweak=1", "LMBTweakWithItem=1", "LMBTweakWithoutItem=1", "WheelTweak=1", "WheelSearchOrder=1", "WheelScrollDirection=0", "ScrollItemScaling=0", "Debug=0"];

/// 默认的配置文件，只把 `key` 这一项换成 `value`。
fn defaults_but(key: &str, value: &str) -> String {
    let mut hit = 0;
    let mut text = String::new();
    for line in DEFAULTS {
        if line.split('=').next() == Some(key) {
            hit += 1;
            text += &format!("{key}={value}\n");
        } else {
            text += &format!("{line}\n");
        }
    }
    assert_eq!(hit, 1, "前提：默认配置里有一项 {key}");
    text
}

/// 只装 Mouse Tweaks 建事件总线，从 `dir` 加载配置。
fn hooks_from(dir: &ConfigDir) -> modapi::Hooks {
    let mods = modlist::selected(Some(&["mousetweaks"])).unwrap_or_else(|e| panic!("模组列表里应有 mousetweaks：{e}"));
    assert_eq!(mods.iter().map(|m| m.id).collect::<Vec<_>>(), ["mousetweaks"], "前提：只装 mousetweaks");
    let hooks = modapi::build(&mods, &modapi::Env::default()).unwrap_or_else(|e| panic!("只装 mousetweaks 时应启动成功：{e}"));
    hooks.load_configs(dir.path()).unwrap_or_else(|e| panic!("加载配置应成功：{e}"));
    hooks
}

/// `n` 个某物品；名字不存在时直接失败。
fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

/// 开着的箱子界面、玩家物品栏，加上加载过配置的事件总线。
struct Rig {
    hooks: modapi::Hooks,
    g: Gui,
    sc: Screen,
    inv: Inventory,
    lv: sim::level::Level,
}

impl Rig {
    /// `cfg` 是加载之前写好的 `MouseTweaks.cfg`；`None` 是没有这个文件（默认配置）。`chest` 是箱子里 (第几格, 东西)。
    fn new(cfg: Option<&str>, chest: &[(usize, Slot)]) -> Self {
        let dir = ConfigDir::new();
        if let Some(text) = cfg {
            dir.write(CFG, text);
        }
        Self::with_hooks(hooks_from(&dir), chest)
    }

    fn with_hooks(hooks: modapi::Hooks, chest: &[(usize, Slot)]) -> Self {
        let mut g = Gui::new(None, None, "en_us");
        g.size = UI;
        let pos = glam::IVec3::new(0, 64, 0);
        let mut items = vec![None; 27];
        for (k, s) in chest.iter().cloned() {
            items[k] = s;
        }
        let mut lv = sim::level::Level::new(1);
        lv.restore(pos, sim::level::Kind::Chest, sim::level::BlockEntity { items, ..Default::default() });
        let block = world::id_of("chest").expect("有箱子");
        let sc = Screen::block(sim::uses::Menu::Chest(pos, None), block, &lv, UI, &[[false; 2]; 4]);
        assert_eq!(sc.chest_rows(), 3, "前提：开的是 27 格的箱子界面");
        let mut r = Self { hooks, g, sc, inv: Inventory::default(), lv };
        for (k, s) in chest.iter().cloned() {
            assert_eq!(r.stack(SlotRef::Box(k)), s, "前提：箱子第 {k} 格里是放进去的东西");
        }
        r
    }

    /// 界面里的格子编号。
    fn slot(&self, r: SlotRef) -> usize {
        self.sc.test_slot_of(r).unwrap_or_else(|| panic!("箱子界面里应有 {r:?}"))
    }

    /// 一次鼠标输入，位置在 `r` 那一格的中心。
    fn send(&mut self, r: SlotRef, input: MouseIn) {
        self.send_shift(r, false, input);
    }

    fn send_shift(&mut self, r: SlotRef, shift: bool, input: MouseIn) {
        let (x, y) = self.sc.test_slot_center(self.slot(r));
        let Self { hooks, g, sc, inv, lv } = self;
        with_port(sc, inv, lv, |sc, port| dispatch(ClientContent::of(hooks), sc, g, port, x, y, shift, input));
    }

    /// 按住左键从箱子第 0 格划到第 1、2 格，松开；`shift` 为真时一直按着 Shift。返回界面里每一格的内容和手上的。
    fn left_drag(&mut self, shift: bool) -> Vec<Slot> {
        self.send_shift(SlotRef::Box(0), shift, MouseIn::Down(0));
        for k in [0, 1, 2] {
            self.send_shift(SlotRef::Box(k), shift, MouseIn::Move);
        }
        self.send_shift(SlotRef::Box(2), shift, MouseIn::Up(0));
        self.all()
    }

    /// 箱子前三格的内容。
    fn first3(&mut self) -> [Slot; 3] {
        [0, 1, 2].map(|k| self.stack(SlotRef::Box(k)))
    }

    /// 鼠标指着 `r` 滚一下，`dy` 是一次滚轮事件的滚动量，正的往上；一格是 1.0。
    fn wheel(&mut self, r: SlotRef, dy: f32) {
        self.send(r, MouseIn::Wheel(dy));
    }

    /// 和 [`Self::wheel`] 同样的滚轮事件，直接发给模组，返回模组点了哪些格子（格子, 键, Shift）。点击照样生效。
    fn wheel_clicks(&mut self, r: SlotRef, dy: f32) -> Vec<(usize, i32, bool)> {
        let (x, y) = self.sc.test_slot_center(self.slot(r));
        let Self { hooks, sc, inv, lv, .. } = self;
        with_port(sc, inv, lv, |sc, port| {
            let mut rec = Recorder { inner: ModScreen { sc, port }, clicks: Vec::new() };
            ClientContent::of(hooks).fire_mouse_scrolled(&mut MouseScrollEvent { x: x as f64, y: y as f64, scroll_y: dy as f64, shift: false }, &mut rec);
            rec.clicks
        })
    }

    /// `r` 那一格里的东西（经容器界面接口读）。
    fn stack(&mut self, r: SlotRef) -> Slot {
        let i = self.slot(r);
        with_port(&mut self.sc, &mut self.inv, &mut self.lv, |sc, port| ModScreen { sc, port }.stack(i))
    }

    /// 界面里每一格的内容，最后是手上拿着的。
    fn all(&mut self) -> Vec<Slot> {
        with_port(&mut self.sc, &mut self.inv, &mut self.lv, |sc, port| {
            let ms = ModScreen { sc, port };
            let mut v: Vec<Slot> = (0..ms.slot_count()).map(|i| ms.stack(i)).collect();
            assert_eq!(v.len(), 27 + 36, "前提：箱子界面有箱子的 27 格和玩家的 36 格");
            v.push(ms.carried());
            v
        })
    }

    /// 按住右键从箱子第 0 格划到第 1、2 格，再划回第 1 格，松开。返回这三格的内容。
    /// 离开按下的那一格之前先在那一格里动一下：真实的鼠标是连续移动的。
    fn right_drag(&mut self) -> [Slot; 3] {
        self.send(SlotRef::Box(0), MouseIn::Down(1));
        for k in [0, 1, 2, 1] {
            self.send(SlotRef::Box(k), MouseIn::Move);
        }
        self.send(SlotRef::Box(1), MouseIn::Up(1));
        [0, 1, 2].map(|k| self.stack(SlotRef::Box(k)))
    }
}

/// 包着真实界面，多记一份模组点过的格子。
struct Recorder<'a, 'b> {
    inner: ModScreen<'a, 'b>,
    clicks: Vec<(usize, i32, bool)>,
}

impl ContainerScreen for Recorder<'_, '_> {
    fn slot_count(&self) -> usize {
        self.inner.slot_count()
    }
    fn slot_under_mouse(&self, x: f64, y: f64) -> Option<usize> {
        self.inner.slot_under_mouse(x, y)
    }
    fn slot_y(&self, slot: usize) -> i32 {
        self.inner.slot_y(slot)
    }
    fn stack(&self, slot: usize) -> Option<Stack> {
        self.inner.stack(slot)
    }
    fn carried(&self) -> Option<Stack> {
        self.inner.carried()
    }
    fn max_stack_size(&self, slot: usize, stack: &Stack) -> i32 {
        self.inner.max_stack_size(slot, stack)
    }
    fn may_place(&self, slot: usize, stack: &Stack) -> bool {
        self.inner.may_place(slot, stack)
    }
    fn is_player_inventory(&self, slot: usize) -> bool {
        self.inner.is_player_inventory(slot)
    }
    fn is_crafting_output(&self, slot: usize) -> bool {
        self.inner.is_crafting_output(slot)
    }
    fn is_ignored(&self, slot: usize) -> bool {
        self.inner.is_ignored(slot)
    }
    fn click_slot(&mut self, slot: usize, button: i32, shift: bool) {
        self.clicks.push((slot, button, shift));
        self.inner.click_slot(slot, button, shift);
    }
    fn disable_rmb_dragging(&mut self) {
        self.inner.disable_rmb_dragging();
    }
}

/// mod-config / Mouse Tweaks 的配置 / 默认文件
#[test]
fn default_file() {
    let dir = ConfigDir::new();
    assert!(dir.files().is_empty(), "前提：配置目录是空的");
    hooks_from(&dir);
    assert_eq!(dir.files(), [CFG], "配置目录里只有 {CFG}");
    let text = dir.read(CFG);
    assert!(!text.contains('\r'), "换行是 LF，没有 CR：{text:?}");
    assert_eq!(text, DEFAULTS.map(|l| format!("{l}\n")).concat(), "依次是 8 项默认值，一行一项");
}

/// mod-config / Mouse Tweaks 的配置 / 关掉滚轮
#[test]
fn wheel_tweak_off() {
    let chest = [(0, st("oak_planks", 5))];
    let off = defaults_but("WheelTweak", "0");

    // 对照：默认配置下同样的操作会点格子、挪动物品
    let mut d = Rig::new(None, &chest);
    let before = d.all();
    d.wheel(SlotRef::Box(0), -1.0);
    assert_ne!(d.all(), before, "对照：默认配置下滚一下会挪动物品");
    assert_eq!(d.stack(SlotRef::Box(0)), st("oak_planks", 4), "对照：默认配置下往下滚一下，箱子第 0 格推走 1 个");
    let mut d = Rig::new(None, &chest);
    assert!(!d.wheel_clicks(SlotRef::Box(0), -1.0).is_empty(), "对照：默认配置下模组点了格子");

    let mut r = Rig::new(Some(&off), &chest);
    assert_eq!(r.all(), before, "前提：两边的格子内容一样");
    r.wheel(SlotRef::Box(0), -1.0);
    assert_eq!(r.all(), before, "WheelTweak=0 时滚一下，每一格和手上的都不变");
    assert_eq!(r.wheel_clicks(SlotRef::Box(0), -1.0), [], "WheelTweak=0 时没有点任何格子");
}

/// mod-config / Mouse Tweaks 的配置 / 滚轮方向反过来
#[test]
fn wheel_direction_inverted() {
    // 两边都有同一种物品，往上拉、往下推都做得了，结果不一样
    let run = |cfg: Option<&str>, dy: f32| {
        let mut r = Rig::new(cfg, &[(0, st("oak_planks", 5))]);
        r.inv.items[12] = st("oak_planks", 7);
        let before = r.all();
        r.wheel(SlotRef::Box(0), dy);
        (before, r.all(), r.stack(SlotRef::Box(0)))
    };
    let (before, up, up_box) = run(None, 1.0);
    assert_ne!(up, before, "前提：默认配置下往上滚确实动了东西");
    assert_eq!(up_box, st("oak_planks", 6), "前提：默认配置下往上滚，从玩家物品栏拉 1 个到箱子第 0 格");
    let (_, down, _) = run(None, -1.0);
    assert_ne!(down, up, "前提：默认配置下往下滚和往上滚的结果不一样");

    let inverted = defaults_but("WheelScrollDirection", "1");
    let (before_inv, down_inv, _) = run(Some(&inverted), -1.0);
    assert_eq!(before_inv, before, "前提：两边的格子内容一样");
    assert_eq!(down_inv, up, "WheelScrollDirection=1 时往下滚，每一格都和默认配置下往上滚一样");
}

/// mod-config / Mouse Tweaks 的配置 / 坏值用默认值，文件不动
#[test]
fn bad_value_uses_default_and_keeps_file() {
    let drag = |mut r: Rig| {
        r.inv.carried = st("stone", 9);
        (r.right_drag(), r.inv.carried)
    };
    let tweaked = ([st("stone", 1), st("stone", 2), st("stone", 1)], st("stone", 5));

    // 对照：默认配置下拖着放有效；关掉以后是原版的平分，说明这个操作分得出有效和无效
    assert_eq!(drag(Rig::new(None, &[])), tweaked, "对照：默认配置下三格依次有 1、2、1 个，手上剩 5 个");
    let off = defaults_but("RMBTweak", "0");
    assert_eq!(drag(Rig::new(Some(&off), &[])), (std::array::from_fn::<_, 3, _>(|_| st("stone", 1)), st("stone", 6)), "对照：RMBTweak=0 时是原版的平分，三格各 1 个，手上剩 6 个");

    let dir = ConfigDir::new();
    let bad = "RMBTweak=abc\n";
    dir.write(CFG, bad);
    let r = Rig::with_hooks(hooks_from(&dir), &[]);
    assert_eq!(dir.read(CFG), bad, "加载以后文件内容还是那一行");
    assert_eq!(dir.files(), [CFG], "没有多出别的文件（备份）");
    assert_eq!(drag(r), tweaked, "RMBTweak=abc 时右键拖着放照常有效");
    assert_eq!(dir.read(CFG), bad, "用过以后文件内容还是那一行");
}

// ---------------- 补充：规格场景没守着的配置项 ----------------

/// 左键拖的格子内容：箱子前三格依次是 4、2、1 个石头。
fn stones() -> [(usize, Slot); 3] {
    [(0, st("stone", 4)), (1, st("stone", 2)), (2, st("stone", 1))]
}

/// 默认配置下不按 Shift 左键拖、按着 Shift 左键拖的结果；顺便断言两种手势都有效。
fn default_left_drags() -> (Vec<Slot>, Vec<Slot>) {
    let mut r = Rig::new(None, &stones());
    let plain = r.left_drag(false);
    assert_eq!((r.first3(), r.inv.carried), ([const { None }; 3], st("stone", 7)), "对照：默认配置下左键拖把同种的都收到手上");
    let mut r = Rig::new(None, &stones());
    let shift = r.left_drag(true);
    assert_eq!((r.first3(), r.inv.carried), ([const { None }; 3], None), "对照：默认配置下按着 Shift 划过的都挪走");
    (plain, shift)
}

/// mod-config / Mouse Tweaks 的配置 / 补充：LMBTweakWithItem
/// 手上拿着东西时 `lmbTweakWithItem` 为假就返回；手上空着、按着 Shift 走的是另一项，不受影响。
#[test]
fn extra_lmb_tweak_with_item_off() {
    let (plain, shift) = default_left_drags();
    let off = defaults_but("LMBTweakWithItem", "0");
    let mut r = Rig::new(Some(&off), &stones());
    let got = r.left_drag(false);
    assert_ne!(got, plain, "LMBTweakWithItem=0 和默认配置的结果不同");
    assert_eq!((r.first3(), r.inv.carried), ([None, st("stone", 2), st("stone", 1)], st("stone", 4)), "LMBTweakWithItem=0 时只拿起按下的那一格，划过的不收");
    assert_eq!(Rig::new(Some(&off), &stones()).left_drag(true), shift, "LMBTweakWithItem=0 时手上空着按 Shift 拖照旧");
}

/// mod-config / Mouse Tweaks 的配置 / 补充：LMBTweakWithoutItem
/// 手上空着时 `lmbTweakWithoutItem` 为假就返回；按下的那一格由原版的 Shift 点击挪走。手上拿着东西的收拢不受影响。
#[test]
fn extra_lmb_tweak_without_item_off() {
    let (plain, shift) = default_left_drags();
    let off = defaults_but("LMBTweakWithoutItem", "0");
    let mut r = Rig::new(Some(&off), &stones());
    let got = r.left_drag(true);
    assert_ne!(got, shift, "LMBTweakWithoutItem=0 和默认配置的结果不同");
    assert_eq!((r.first3(), r.inv.carried), ([None, st("stone", 2), st("stone", 1)], None), "LMBTweakWithoutItem=0 时只挪走按下的那一格，划过的不挪");
    assert_eq!(Rig::new(Some(&off), &stones()).left_drag(false), plain, "LMBTweakWithoutItem=0 时左键拖着收照旧");
}

/// mod-config / Mouse Tweaks 的配置 / 补充：WheelSearchOrder
/// 只管往上拉时从哪一格拉（`findPullSlot`）：0 从第一格往后找，1 从最后一格往前找。
/// 箱子界面的格子先是箱子，再是背包第 9～35 格，最后是快捷栏第 0～8 格（`ChestMenu`）。
#[test]
fn extra_wheel_search_order() {
    let run = |cfg: Option<&str>| {
        let mut r = Rig::new(cfg, &[(0, st("oak_planks", 5))]);
        for k in [3, 12, 20] {
            r.inv.items[k] = st("oak_planks", 7);
        }
        r.wheel(SlotRef::Box(0), 1.0);
        assert_eq!(r.stack(SlotRef::Box(0)), st("oak_planks", 6), "两种顺序都拉了 1 个到箱子第 0 格");
        [12, 20, 3].map(|k| r.inv.items[k].clone())
    };
    let default = run(None);
    let first = run(Some(&defaults_but("WheelSearchOrder", "0")));
    assert_ne!(first, default, "WheelSearchOrder=0 和默认配置的结果不同");
    assert_eq!(default, [st("oak_planks", 7), st("oak_planks", 7), st("oak_planks", 6)], "默认（1）从最后一格往前找，拉的是快捷栏第 3 格");
    assert_eq!(first, [st("oak_planks", 6), st("oak_planks", 7), st("oak_planks", 7)], "WheelSearchOrder=0 从第一格往后找，拉的是背包第 12 格");
}

/// 箱子第 0 格 5 个、玩家第 12 格 7 个橡木木板，指着 `at` 滚一下以后每一格的内容。
fn scroll_at(cfg: Option<&str>, at: SlotRef, dy: f32) -> Vec<Slot> {
    let mut r = Rig::new(cfg, &[(0, st("oak_planks", 5))]);
    r.inv.items[12] = st("oak_planks", 7);
    let before = r.all();
    r.wheel(at, dy);
    let after = r.all();
    assert_ne!(after, before, "前提：指着 {at:?} 滚 {dy} 动了东西（配置 {cfg:?}）");
    after
}

/// 断言配置 `value` 下，指着 `flipped` 滚的方向和默认配置相反，指着 `same` 滚的和默认配置一样。
fn check_direction(value: &str, flipped: SlotRef, same: SlotRef) {
    let cfg = defaults_but("WheelScrollDirection", value);
    for at in [flipped, same] {
        assert_ne!(scroll_at(None, at, 1.0), scroll_at(None, at, -1.0), "前提：默认配置下指着 {at:?} 往上滚和往下滚的结果不同");
    }
    for dy in [1.0, -1.0] {
        let got = scroll_at(Some(&cfg), flipped, dy);
        assert_ne!(got, scroll_at(None, flipped, dy), "WheelScrollDirection={value} 时指着 {flipped:?} 滚 {dy} 和默认配置的结果不同");
        assert_eq!(got, scroll_at(None, flipped, -dy), "WheelScrollDirection={value} 时指着 {flipped:?} 滚 {dy} 和默认配置下反着滚一样");
        assert_eq!(scroll_at(Some(&cfg), same, dy), scroll_at(None, same, dy), "WheelScrollDirection={value} 时指着 {same:?} 滚 {dy} 和默认配置一样");
    }
}

/// mod-config / Mouse Tweaks 的配置 / 补充：WheelScrollDirection（2，看另一边在上面还是下面）
/// 另一边在上面时反过来：指着玩家的格子（箱子在上面）往上滚是推上去；指着箱子的格子不变。
#[test]
fn extra_wheel_direction_position_aware() {
    check_direction("2", SlotRef::Inv(12), SlotRef::Box(0));
}

/// mod-config / Mouse Tweaks 的配置 / 补充：WheelScrollDirection（3，看位置再反过来）
/// 玩家的格子反两次，和默认一样；箱子的格子反一次。
#[test]
fn extra_wheel_direction_position_aware_inverted() {
    check_direction("3", SlotRef::Box(0), SlotRef::Inv(12));
}

/// mod-config / Mouse Tweaks 的配置 / 补充：ScrollItemScaling
/// 0 按滚动量，不满一格的攒着；1 每个事件只看方向，算一格。
/// 一个事件的滚动量不是 1 是走得到的：滚轮灵敏度不是 1、触摸板、滚得快时系统并成一个事件。
#[test]
fn extra_scroll_item_scaling() {
    let one = defaults_but("ScrollItemScaling", "1");
    let run = |cfg: Option<&str>, dys: &[f32]| {
        let mut r = Rig::new(cfg, &[(0, st("oak_planks", 5))]);
        for &dy in dys {
            r.wheel(SlotRef::Box(0), dy);
        }
        r.stack(SlotRef::Box(0))
    };
    assert_eq!(run(None, &[-3.0]), st("oak_planks", 2), "对照：默认配置下一个 3 格的事件推走 3 个");
    assert_eq!(run(Some(&one), &[-3.0]), st("oak_planks", 4), "ScrollItemScaling=1 时一个 3 格的事件只推走 1 个");
    assert_eq!(run(None, &[-0.5]), st("oak_planks", 5), "对照：默认配置下半格的事件先攒着，不推");
    assert_eq!(run(None, &[-0.5, -0.5]), st("oak_planks", 4), "对照：默认配置下两个半格攒成一格，推走 1 个");
    assert_eq!(run(Some(&one), &[-0.5]), st("oak_planks", 4), "ScrollItemScaling=1 时半格的事件也推走 1 个");
}

/// mod-config / Mouse Tweaks 的配置 / 补充：缺的键当默认值
#[test]
fn extra_missing_keys_use_defaults() {
    let only = "WheelTweak=0\n";
    let (plain, shift) = default_left_drags();
    // 两项左键的都关掉时结果不同，说明下面的"和默认一样"不是碰巧
    let off = "LMBTweakWithItem=0\nLMBTweakWithoutItem=0\n";
    assert_ne!(Rig::new(Some(off), &stones()).left_drag(false), plain, "前提：关掉以后左键拖的结果和默认不同");
    assert_ne!(Rig::new(Some(off), &stones()).left_drag(true), shift, "前提：关掉以后按着 Shift 拖的结果和默认不同");

    let dir = ConfigDir::new();
    dir.write(CFG, only);
    let mut r = Rig::with_hooks(hooks_from(&dir), &stones());
    let before = r.all();
    r.wheel(SlotRef::Box(0), -1.0);
    assert_eq!(r.all(), before, "文件里写了的 WheelTweak=0 生效，滚轮不挪物品");
    let mut d = Rig::new(None, &stones());
    d.wheel(SlotRef::Box(0), -1.0);
    assert_ne!(d.all(), before, "对照：默认配置下同样滚一下会挪动物品");

    assert_eq!(r.left_drag(false), plain, "没写的 LMBTweakWithItem 当默认值，左键拖和默认配置一样");
    assert_eq!(Rig::new(Some(only), &stones()).left_drag(true), shift, "没写的 LMBTweakWithoutItem 当默认值，按着 Shift 拖和默认配置一样");
    assert_eq!(dir.read(CFG), only, "缺的键不补进文件");
}
