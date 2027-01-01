//! Mouse Tweaks（`mousetweaks`）：照 26.3 NeoForge 版 2.31 的 jar 移植（openspec 变更 mod-client-ui，design.md D10，`specs/mousetweaks`）。
//!
//! 照抄 Mouse Tweaks 2.31（MouseTweaks-neoforge-mc26.3-2.31.jar）的字节码：
//! `yalter/mousetweaks/Main`（`onMouseClicked`、`onMouseReleased`、`onMouseDrag`、`onMouseScrolled`、`rmbTweakMaybeClickSlot`、
//! `findPullSlot`、`findPushSlots`、`areStacksCompatible`）、`neoforge/MouseTweaksNeo`（挂在哪几个事件上）、`Config`（[`config`]）。
//! 改动：`IGuiScreenHandler` 换成 [`ContainerScreen`]，`Slot` 换成界面里的格子编号；`ItemStack` 是可变对象、
//! 原件拿着同一个对象看它被点格子改掉以后的数量，这里每次重新读 [`ContainerScreen::carried`]；
//! 原件在界面换了时（`updateScreen`）清掉状态，`ContainerScreen` 没有界面身份，状态留到下次按下时照原件重设。
//!
//! 只通过容器界面的鼠标事件和 [`ContainerScreen`] 工作，不需要 jar。四个处理器都不取消事件（原件 `Main` 的四个方法在这些路径上都返回 false）。

pub mod config;
pub mod screen;

use modapi::client::event::ClientEvents;
use modapi::client::{ClientRegistrar, ContainerScreen, MOUSE_LEFT, MOUSE_RIGHT, MouseButtonEvent, MouseScrollEvent};
use modapi::{ModDef, Registrar, Stack};
use std::sync::{Arc, Mutex, MutexGuard};

/// Mouse Tweaks 模组。
pub static MOD: ModDef = ModDef { id: "mousetweaks", deps: &[], init };

/// 原件 `MouseButton`：`fromEventButton` 只认 1（左）和 3（右），别的键整个忽略；`getValue` 左 0 右 1（`clickSlot` 的键）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Button {
    Left,
    Right,
}

impl Button {
    fn from_event(b: i32) -> Option<Self> {
        match b {
            MOUSE_LEFT => Some(Self::Left),
            MOUSE_RIGHT => Some(Self::Right),
            _ => None,
        }
    }
}

const LEFT: i32 = 0;
const RIGHT: i32 = 1;

/// 原件 `Main` 的静态字段（除了 `handler`、`openScreen`）。
#[derive(Default, Debug)]
pub struct State {
    /// `config`：读配置目录以前是默认值。
    cfg: config::Config,
    /// `oldSelectedSlot`
    old: Option<usize>,
    /// `accumulatedScrollDelta`
    scroll: f64,
    /// `canDoLMBDrag`
    lmb: bool,
    /// `canDoRMBDrag`
    rmb: bool,
    /// `rmbTweakLeftOriginalSlot`
    rmb_left_original: bool,
    /// 配置目录；还没给时设置界面不读写文件。
    dir: Option<std::path::PathBuf>,
}

impl State {
    /// `Main.config.read()`
    fn reload(&mut self) {
        if let Some(d) = &self.dir {
            self.cfg = config::Config::load(d);
        }
    }

    /// `Main.config.save()`
    fn save(&self) {
        if let Some(d) = &self.dir {
            self.cfg.save(d);
        }
    }
}

type Shared = Arc<Mutex<State>>;

fn lock(s: &Shared) -> MutexGuard<'_, State> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// 照 `MouseTweaksNeo`：按下、松开、拖动挂 `Pre`，滚轮挂 `MouseScrolled.Post`。
pub fn init(r: &mut Registrar) {
    let st: Shared = Arc::default();
    let s = st.clone();
    r.on_config_dir(move |dir| {
        let mut s = lock(&s);
        s.dir = Some(dir.to_path_buf());
        s.reload();
    });
    let s = st.clone();
    r.register_config_screen(move || Box::new(screen::ConfigScreen(s.clone())));
    let s = st.clone();
    r.on_mouse_pressed(move |ev, sc| on_mouse_clicked(&mut lock(&s), ev, sc));
    let s = st.clone();
    r.on_mouse_released(move |ev, _| on_mouse_released(&mut lock(&s), ev));
    let s = st.clone();
    r.on_mouse_dragged(move |ev, sc| on_mouse_drag(&mut lock(&s), ev, sc));
    r.on_mouse_scrolled(move |ev, sc| on_mouse_scrolled(&mut lock(&st), ev, sc));
}

/// `Main.areStacksCompatible`：有一边是空的，或者同一种、组件一样。
fn compatible(a: Option<&Stack>, b: Option<&Stack>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.same(b),
        _ => true,
    }
}

fn count(s: Option<Stack>) -> i32 {
    s.map_or(0, |s| s.count as i32)
}

/// `BundleItem`：收纳袋和 16 种颜色的收纳袋。
fn is_bundle(s: &Stack) -> bool {
    let n = s.name();
    n == "bundle" || n.ends_with("_bundle")
}

/// `Main.onMouseClicked`（在原版点击之前，看的是点之前手上的东西）。
fn on_mouse_clicked(st: &mut State, ev: &MouseButtonEvent, sc: &mut dyn ContainerScreen) {
    let Some(button) = Button::from_event(ev.button) else { return };
    st.old = sc.slot_under_mouse(ev.x, ev.y);
    let carried = sc.carried();
    match button {
        Button::Left => {
            if carried.is_none() {
                st.lmb = true;
            }
        }
        Button::Right => {
            if carried.is_none() || !st.cfg.rmb_tweak {
                return;
            }
            st.rmb = true;
            st.rmb_left_original = false;
        }
    }
}

/// `Main.onMouseReleased`
fn on_mouse_released(st: &mut State, ev: &MouseButtonEvent) {
    match Button::from_event(ev.button) {
        Some(Button::Left) => st.lmb = false,
        Some(Button::Right) => st.rmb = false,
        None => {}
    }
}

/// `Main.rmbTweakMaybeClickSlot`：往这一格右键放 1 个；空手、不该碰的、结果格、放了别的、满了的跳过（收纳袋不看后两条）。
fn rmb_maybe_click(sc: &mut dyn ContainerScreen, slot: Option<usize>, carried: Option<Stack>) {
    let (Some(slot), Some(carried)) = (slot, carried) else { return };
    if sc.is_ignored(slot) || sc.is_crafting_output(slot) {
        return;
    }
    if !is_bundle(&carried) {
        let s = sc.stack(slot);
        if !compatible(s.as_ref(), Some(&carried)) {
            return;
        }
        if let Some(s) = s
            && s.count as i32 == sc.max_stack_size(slot, &s)
        {
            return;
        }
    }
    sc.click_slot(slot, RIGHT, false);
}

/// `Main.onMouseDrag`（在原版拖动之前）。
fn on_mouse_drag(st: &mut State, ev: &MouseButtonEvent, sc: &mut dyn ContainerScreen) {
    let Some(button) = Button::from_event(ev.button) else { return };
    let slot = sc.slot_under_mouse(ev.x, ev.y);
    if slot == st.old {
        return;
    }
    let carried = sc.carried();
    if st.rmb && button == Button::Right && !st.rmb_left_original {
        st.rmb_left_original = true;
        sc.disable_rmb_dragging();
        rmb_maybe_click(sc, st.old, carried.clone());
    }
    st.old = slot;
    let Some(slot) = slot else { return };
    if sc.is_ignored(slot) {
        return;
    }
    match button {
        Button::Left => {
            if !st.lmb {
                return;
            }
            let Some(s) = sc.stack(slot) else { return };
            // 原件看键盘上的左右 Shift（225、229）
            let shift = ev.shift;
            match carried {
                None => {
                    if !st.cfg.lmb_tweak_without_item || !shift {
                        return;
                    }
                    sc.click_slot(slot, LEFT, true);
                }
                Some(c) => {
                    if !st.cfg.lmb_tweak_with_item || !compatible(Some(&s), Some(&c)) {
                        return;
                    }
                    if shift {
                        sc.click_slot(slot, LEFT, true);
                    } else {
                        if c.count as i32 + s.count as i32 > c.max() as i32 {
                            return;
                        }
                        sc.click_slot(slot, LEFT, false);
                        if !sc.is_crafting_output(slot) {
                            sc.click_slot(slot, LEFT, false);
                        }
                    }
                }
            }
        }
        Button::Right => {
            if !st.rmb {
                return;
            }
            // 原件拿的是同一个 ItemStack 对象，上面放过 1 个以后数量已经变了
            let carried = sc.carried();
            rmb_maybe_click(sc, Some(slot), carried);
        }
    }
}

/// `Main.onMouseScrolled`（`MouseScrolled.Post`：界面没用掉这次滚动时才到这里）。
fn on_mouse_scrolled(st: &mut State, ev: &MouseScrollEvent, sc: &mut dyn ContainerScreen) {
    if !st.cfg.wheel_tweak {
        return;
    }
    let Some(slot) = sc.slot_under_mouse(ev.x, ev.y) else { return };
    if sc.is_ignored(slot) {
        return;
    }
    let stack = sc.stack(slot);
    let delta = st.cfg.scroll_item_scaling.scale(ev.scroll_y);
    if st.scroll != 0.0 && config::java_signum(delta) != config::java_signum(st.scroll) {
        st.scroll = 0.0;
    }
    st.scroll += delta;
    let n = st.scroll as i32;
    st.scroll -= n as f64;
    if n == 0 {
        return;
    }
    let mut amount = n.abs();
    let mut push = n < 0;
    if st.cfg.wheel_scroll_direction.is_position_aware() && other_inventory_is_above(sc, slot) {
        push = !push;
    }
    if st.cfg.wheel_scroll_direction.is_inverted() {
        push = !push;
    }
    let Some(stack) = stack else { return };
    let carried = sc.carried();
    if sc.is_crafting_output(slot) {
        if !compatible(Some(&stack), carried.as_ref()) {
            return;
        }
        if carried.is_none() {
            if !push {
                return;
            }
            while amount > 0 {
                amount -= 1;
                let Some(targets) = find_push_slots(sc, slot, stack.count as i32, true) else { break };
                sc.click_slot(slot, LEFT, false);
                for (k, &t) in targets.iter().enumerate() {
                    if k == targets.len() - 1 {
                        sc.click_slot(t, LEFT, false);
                    } else {
                        // 原件是 `t.getMaxStackSize(t.getItem()) - t.getItem().getCount()`；空格子的上限这里拿结果的物品算
                        let ts = sc.stack(t);
                        let mut space = sc.max_stack_size(t, ts.as_ref().unwrap_or(&stack)) - count(ts);
                        while space > 0 {
                            space -= 1;
                            sc.click_slot(t, RIGHT, false);
                        }
                    }
                }
            }
        } else {
            while amount > 0 {
                amount -= 1;
                sc.click_slot(slot, LEFT, false);
            }
        }
        return;
    }
    // 手上拿着能叠的东西时什么也不做
    if carried.as_ref().is_some_and(|c| compatible(Some(&stack), Some(c))) {
        return;
    }
    if push {
        if let Some(c) = &carried
            && !sc.may_place(slot, c)
        {
            return;
        }
        amount = amount.min(stack.count as i32);
        // 原件这里 `assert pushSlots != null`（不要求全放下时不会是 null）
        let Some(targets) = find_push_slots(sc, slot, amount, false) else { return };
        if targets.is_empty() {
            return;
        }
        let had = carried.is_some();
        let button = if carried.is_none() && stack.count as i32 <= amount { LEFT } else { RIGHT };
        sc.click_slot(slot, button, false);
        let Some(now) = sc.carried() else { return };
        amount = amount.min(now.count as i32);
        for t in targets {
            let space = sc.max_stack_size(t, &now) - count(sc.stack(t));
            let mut k = space.min(amount);
            amount -= k;
            while k > 0 {
                k -= 1;
                sc.click_slot(t, RIGHT, false);
            }
        }
        let still = sc.carried().is_some();
        if had || still {
            let b = if had && still { RIGHT } else { LEFT };
            sc.click_slot(slot, b, false);
        }
        return;
    }
    // 往上滚：从另一边拉过来
    let mut space = sc.max_stack_size(slot, &stack) - stack.count as i32;
    amount = amount.min(space);
    while amount > 0 {
        let Some(p) = find_pull_slot(sc, slot, st.cfg.wheel_search_order) else { break };
        let ps = sc.stack(p);
        let pc = count(ps);
        if sc.is_crafting_output(p) {
            if space < pc {
                break;
            }
            space -= pc;
            amount = (amount - 1).min(space);
            if let Some(c) = &carried
                && !sc.may_place(slot, c)
            {
                break;
            }
            sc.click_slot(slot, LEFT, false);
            sc.click_slot(p, LEFT, false);
            sc.click_slot(slot, LEFT, false);
            continue;
        }
        let had = carried.is_some();
        if let Some(c) = &carried
            && !sc.may_place(p, c)
        {
            break;
        }
        let button = if carried.is_none() && pc == 1 { LEFT } else { RIGHT };
        sc.click_slot(p, button, false);
        let held = count(sc.carried());
        let k = held.min(amount);
        if k == held {
            sc.click_slot(slot, LEFT, false);
        } else {
            for _ in 0..k {
                sc.click_slot(slot, RIGHT, false);
            }
        }
        space -= k;
        amount -= k;
        let still = sc.carried().is_some();
        if had || still {
            let b = if had && still { RIGHT } else { LEFT };
            sc.click_slot(p, b, false);
        }
    }
}

/// `Main.otherInventoryIsAbove`：另一边的格子大多在这一格上面（默认方向用不到）。
fn other_inventory_is_above(sc: &dyn ContainerScreen, slot: usize) -> bool {
    let (player, y) = (sc.is_player_inventory(slot), sc.slot_y(slot));
    let others = (0..sc.slot_count()).filter(|&i| sc.is_player_inventory(i) != player);
    let (above, below): (Vec<_>, Vec<_>) = others.partition(|&i| sc.slot_y(i) < y);
    above.len() > below.len()
}

/// `Main.findPullSlot`：另一边第一格同种、非空的（默认从后往前找）。
fn find_pull_slot(sc: &dyn ContainerScreen, slot: usize, order: config::WheelSearchOrder) -> Option<usize> {
    let item = sc.stack(slot);
    let not_player = !sc.is_player_inventory(slot);
    let n = sc.slot_count();
    let order: Box<dyn Iterator<Item = usize>> = match order {
        config::WheelSearchOrder::FirstToLast => Box::new(0..n),
        config::WheelSearchOrder::LastToFirst => Box::new((0..n).rev()),
    };
    for i in order {
        if sc.is_ignored(i) || sc.is_player_inventory(i) != not_player {
            continue;
        }
        let Some(s) = sc.stack(i) else { continue };
        if !compatible(item.as_ref(), Some(&s)) {
            continue;
        }
        return Some(i);
    }
    None
}

/// `Main.findPushSlots`：把 `count` 个推到另一边要用哪几格（先没满的同种，再能放的空格，按格子顺序）；
/// `must_distribute_all` 为真时放不下全部就是 `None`。
fn find_push_slots(sc: &dyn ContainerScreen, slot: usize, mut count: i32, must_distribute_all: bool) -> Option<Vec<usize>> {
    let item = sc.stack(slot)?;
    let not_player = !sc.is_player_inventory(slot);
    let mut good = Vec::new();
    let mut empty = Vec::new();
    let mut i = 0;
    while i != sc.slot_count() && count > 0 {
        let k = i;
        i += 1;
        if sc.is_ignored(k) || sc.is_player_inventory(k) != not_player || sc.is_crafting_output(k) {
            continue;
        }
        match sc.stack(k) {
            None => {
                if sc.may_place(k, &item) {
                    empty.push(k);
                }
            }
            Some(s) => {
                let max = sc.max_stack_size(k, &s);
                if compatible(Some(&item), Some(&s)) && (s.count as i32) < max {
                    good.push(k);
                    count -= count.min(max - s.count as i32);
                }
            }
        }
    }
    let mut j = 0;
    while j != empty.len() && count > 0 {
        let k = empty[j];
        good.push(k);
        count -= count.min(sc.max_stack_size(k, &item));
        j += 1;
    }
    if count > 0 && must_distribute_all {
        return None;
    }
    Some(good)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 假界面：格子 0..p 是玩家物品栏，其余是另一边；`out` 是结果格；上限都是物品自己的。
    struct Fake {
        slots: Vec<Option<Stack>>,
        player: usize,
        out: Option<usize>,
        carried: Option<Stack>,
        clicks: Vec<(usize, i32, bool)>,
    }

    impl ContainerScreen for Fake {
        fn slot_count(&self) -> usize {
            self.slots.len()
        }
        fn slot_under_mouse(&self, _x: f64, _y: f64) -> Option<usize> {
            None
        }
        fn slot_y(&self, _slot: usize) -> i32 {
            0
        }
        fn stack(&self, slot: usize) -> Option<Stack> {
            self.slots[slot].clone()
        }
        fn carried(&self) -> Option<Stack> {
            self.carried.clone()
        }
        fn max_stack_size(&self, _slot: usize, stack: &Stack) -> i32 {
            stack.max() as i32
        }
        fn may_place(&self, slot: usize, _stack: &Stack) -> bool {
            Some(slot) != self.out
        }
        fn is_player_inventory(&self, slot: usize) -> bool {
            slot < self.player
        }
        fn is_crafting_output(&self, slot: usize) -> bool {
            Some(slot) == self.out
        }
        fn is_ignored(&self, _slot: usize) -> bool {
            false
        }
        fn click_slot(&mut self, slot: usize, button: i32, shift: bool) {
            self.clicks.push((slot, button, shift));
        }
        fn disable_rmb_dragging(&mut self) {}
    }

    fn st(n: &str, c: u8) -> Option<Stack> {
        Stack::named(n, c)
    }

    fn fake(slots: Vec<Option<Stack>>, player: usize) -> Fake {
        Fake { slots, player, out: None, carried: None, clicks: Vec::new() }
    }

    #[test]
    fn java_signum_of_zero() {
        assert_eq!(config::java_signum(0.0), 0.0);
        assert_eq!(config::java_signum(-2.5), -1.0);
        assert_eq!(config::java_signum(0.5), 1.0);
    }

    /// 先没满的同种，再空格；只找另一边；跳过结果格。
    #[test]
    fn push_slots_partial_first_then_empty() {
        // 0、1 是玩家的；2 空、3 有 60 个同种、4 是结果格、5 空
        let mut f = fake(vec![st("stone", 10), None, None, st("stone", 60), None, None], 2);
        f.out = Some(4);
        assert_eq!(find_push_slots(&f, 0, 10, false), Some(vec![3, 2]));
        assert_eq!(find_push_slots(&f, 0, 4, false), Some(vec![3]));
    }

    /// 要求全放下时放不下是 None，不要求时给能放的那些。
    #[test]
    fn push_slots_must_distribute_all() {
        let f = fake(vec![st("stone", 64), st("dirt", 1)], 1);
        assert_eq!(find_push_slots(&f, 0, 5, true), None);
        assert_eq!(find_push_slots(&f, 0, 5, false), Some(vec![]));
    }

    /// 默认从后往前找另一边同种、非空的。
    #[test]
    fn pull_slot_last_to_first() {
        let f = fake(vec![st("stone", 1), st("stone", 3), st("stone", 2), None, st("stone", 5), st("dirt", 1)], 2);
        assert_eq!(find_pull_slot(&f, 0, config::WheelSearchOrder::LastToFirst), Some(4));
        // 从另一边拉：找玩家这边
        assert_eq!(find_pull_slot(&f, 4, config::WheelSearchOrder::LastToFirst), Some(1));
        // WheelSearchOrder=0：从前往后找
        assert_eq!(find_pull_slot(&f, 0, config::WheelSearchOrder::FirstToLast), Some(2));
    }

    /// 手上拿着能叠的东西时滚轮什么也不做。
    #[test]
    fn wheel_does_nothing_holding_same() {
        let mut f = fake(vec![st("stone", 3), None], 1);
        f.carried = st("stone", 1);
        let mut s = State::default();
        // 指着第 0 格：假界面的 slot_under_mouse 总是 None，换成直接给格子的版本
        struct At<'a>(&'a mut Fake);
        impl ContainerScreen for At<'_> {
            fn slot_count(&self) -> usize {
                self.0.slot_count()
            }
            fn slot_under_mouse(&self, _x: f64, _y: f64) -> Option<usize> {
                Some(0)
            }
            fn slot_y(&self, slot: usize) -> i32 {
                self.0.slot_y(slot)
            }
            fn stack(&self, slot: usize) -> Option<Stack> {
                self.0.stack(slot)
            }
            fn carried(&self) -> Option<Stack> {
                self.0.carried()
            }
            fn max_stack_size(&self, slot: usize, stack: &Stack) -> i32 {
                self.0.max_stack_size(slot, stack)
            }
            fn may_place(&self, slot: usize, stack: &Stack) -> bool {
                self.0.may_place(slot, stack)
            }
            fn is_player_inventory(&self, slot: usize) -> bool {
                self.0.is_player_inventory(slot)
            }
            fn is_crafting_output(&self, slot: usize) -> bool {
                self.0.is_crafting_output(slot)
            }
            fn is_ignored(&self, slot: usize) -> bool {
                self.0.is_ignored(slot)
            }
            fn click_slot(&mut self, slot: usize, button: i32, shift: bool) {
                self.0.click_slot(slot, button, shift)
            }
            fn disable_rmb_dragging(&mut self) {}
        }
        on_mouse_scrolled(&mut s, &MouseScrollEvent { x: 0.0, y: 0.0, scroll_y: -1.0, shift: false }, &mut At(&mut f));
        assert!(f.clicks.is_empty(), "不该点格子：{:?}", f.clicks);
        assert_eq!(s.scroll, 0.0, "满 1 格的滚动量用掉了");
    }
}
