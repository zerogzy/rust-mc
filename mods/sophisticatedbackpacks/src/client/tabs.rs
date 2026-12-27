//! 背包右边的标签页（UpgradeSettingsTabControl）：第一个是存储设置，后面每张有设置的升级卡一页。
//! 位置、贴图坐标照原版各个 *UpgradeTab / FilterLogicControlBase / CookingLogicControl / BlockConverterRecipeControl。
//! 格子、按钮的规则在权威一侧（`game::menu::pack`），这里只管画在哪、点到了哪个。

use super::screen::{CTL, Hit, ICONS, Screen, on_slot, over, truncate};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::{Edit, Reply};
use ::game::menu::Port;
use ::game::menu::pack::{Button as B, Cell, PackAct, has_tab, result};
use crate::gui::screen::tooltip;
use crate::guns::ui::{In, Out};
use crate::inventory::{Inventory, Slot, Stack};
use sim::backpack::{self as bp, Filter, Info, Kind, Upgrade, flag, num};
use sim::level::Level;
use sim::rules::rules;
use winit::keyboard::KeyCode;

const SLOTS: &str = "gui/sophisticated/slots_background";
const WHITE: u32 = 0xFFFF_FFFF;
const LABEL: u32 = 0xFF40_4040;
const GRAY: u32 = 0xFFAA_AAAA;
const DARK_GRAY: u32 = 0xFF55_5555;

/// 标签页自己记着的东西（不存档的）。
#[derive(Default)]
pub struct State {
    /// 铁砧起名框：(哪张卡, 为哪件东西填的名字, 框)。
    name: Option<(usize, Slot, Edit)>,
    name_focus: bool,
    name_rect: [f32; 4],
    /// 铁砧第一格东西本来的名字（没改过名时框里显示的）。
    plain: String,
    /// 切石：第一个显示的配方、滑块位置、拖着滑块。
    cut_off: usize,
    cut_slider: f32,
    cut_drag: bool,
    /// 标签：拿来挑标签的东西、加 / 删时选中第几个。
    tag_pick: Slot,
    tag_add: usize,
    tag_rem: usize,
    /// 补货：正在用滚轮改目标的过滤格 (第几格, 目标)。
    refill: Option<(usize, u8)>,
}

#[derive(Clone, Copy)]
struct Tab {
    /// 第几个升级格。
    k: usize,
    s: Stack,
    f: Info,
    /// lv.upgrades 里第几份。
    u: usize,
    x: f32,
    y: f32,
}

/// 所有标签（第一个 None = 存储设置）和它们的位置：一个比一个低 25。
fn list(scr: &Screen, lv: &Level) -> Vec<(Option<Tab>, f32, f32)> {
    let p = &lv.backpacks[scr.pack];
    let x = scr.left + scr.w;
    let mut y = scr.top + 4.0;
    let mut out = vec![(None, x, y)];
    for (k, s, f) in p.installed() {
        if !has_tab(f.kind) {
            continue;
        }
        let Some(u) = bp::upgrade_index(s.tag).filter(|&u| u < lv.upgrades.len()) else { continue };
        y += 25.0;
        out.push((Some(Tab { k, s, f, u, x, y }), x, y));
    }
    out
}

fn open_tab(scr: &Screen, lv: &Level) -> Option<Tab> {
    let t = lv.backpacks[scr.pack].tab as usize;
    if t == 0 {
        return None;
    }
    list(scr, lv).into_iter().filter_map(|e| e.0).find(|e| e.k + 1 == t)
}

// ---------------------------------------------------------------- 布局

/// 打开的页里的格子。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum S {
    /// 过滤格（只记样子，不放东西）。
    Filter(usize),
    /// 自动熔炼的燃料过滤格。
    Fuel(usize),
    /// 标签模式下拿来挑标签的格子。
    Tag,
    /// 卡自己的真格子（熔炉、合成格、切石、铁砧、储罐）。
    Real(usize),
    /// 成品格（合成、切石、铁砧）。
    Result,
}

/// 一块过滤控件（FilterLogicControlBase）。
#[derive(Clone, Copy)]
struct FBox {
    x: f32,
    y: f32,
    n: usize,
    per: usize,
    top: f32,
    tags: bool,
    fuel: bool,
}

#[derive(Default)]
struct L {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    btns: Vec<(f32, f32, B)>,
    slots: Vec<(f32, f32, S)>,
    boxes: Vec<FBox>,
    cook: Option<(f32, f32)>,
    cutter: Option<(f32, f32)>,
}

impl L {
    /// SettingsTabBase.updateOpenTabDimension：右、下各留 6。
    fn grow(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.w = self.w.max(x + w + 6.0 - self.x);
        self.h = self.h.max(y + h + 6.0 - self.y);
    }

    fn toggle(&mut self, dx: f32, b: B) {
        let (x, y) = (self.x + dx, self.y + 24.0);
        self.btns.push((x, y, b));
        self.grow(x, y, 18.0, 18.0);
    }

    /// 过滤控件：按钮一行（有的话），下面格子；标签模式下是标签表 + 一格 + 三个按钮。返回高。
    #[allow(clippy::too_many_arguments)]
    fn filter(&mut self, dx: f32, dy: f32, n: usize, per: usize, btns: &[B], f: &Filter<Stack>, fuel: bool) -> f32 {
        let (x, y) = (self.x + dx, self.y + dy);
        let per = per.max(1);
        let tags = btns.contains(&B::Primary) && f.primary == 2;
        let top = if btns.is_empty() { 0.0 } else { 21.0 };
        let rows = n.div_ceil(per);
        let mut bw = 0.0f32;
        for &b in btns {
            let col = match b {
                B::Primary => 1.0,
                B::Durability => 2.0,
                B::Nbt => 3.0,
                _ => 0.0,
            };
            bw = bw.max((col + 1.0) * 18.0);
            if tags && matches!(b, B::Durability | B::Nbt) {
                continue;
            }
            self.btns.push((x + col * 18.0, y, b));
        }
        let h = if tags {
            let th = (rows.saturating_sub(1) * 18) as f32;
            let ty = y + top + th;
            self.slots.push((x + 1.0, ty + 1.0, S::Tag));
            for (k, b) in [B::AddTag, B::RemoveTag, B::AnyTag].into_iter().enumerate() {
                self.btns.push((x + 18.0 * (k + 1) as f32, ty, b));
            }
            top + th + 18.0
        } else {
            for i in 0..n {
                let s = if fuel { S::Fuel(i) } else { S::Filter(i) };
                self.slots.push((x + 1.0 + (i % per) as f32 * 18.0, y + top + 1.0 + (i / per) as f32 * 18.0, s));
            }
            top + (rows * 18) as f32
        };
        self.boxes.push(FBox { x, y, n, per, top, tags, fuel });
        self.grow(x, y, ((per * 18) as f32).max(bw), h);
        h
    }

    /// CookingLogicControl：68×54，原料 (1,1)、燃料 (1,37)、产物 (47,19)。
    fn cook(&mut self, dx: f32, dy: f32) {
        let (x, y) = (self.x + dx, self.y + dy);
        self.cook = Some((x, y));
        self.slots.push((x + 1.0, y + 1.0, S::Real(0)));
        self.slots.push((x + 1.0, y + 37.0, S::Real(1)));
        self.slots.push((x + 47.0, y + 19.0, S::Real(2)));
        self.grow(x, y, 68.0, 54.0);
    }
}

fn layout(t: &Tab, u: &Upgrade<Stack>) -> L {
    let mut l = L { x: t.x, y: t.y, ..Default::default() };
    let (x, y) = (t.x, t.y);
    let adv = t.f.advanced;
    let (n, per) = t.f.filter;
    let full = |ty: u8| vec![B::Type(ty), B::Primary, B::Durability, B::Nbt];
    let fb = |ty: u8| if adv { full(ty) } else { vec![B::Type(ty)] };
    match t.f.kind {
        Kind::Pickup => {
            l.filter(3.0, 24.0, n, per, &fb(1), &u.filter, false);
        }
        Kind::Filter => {
            l.toggle(3.0, B::Direction);
            l.filter(3.0, 44.0, n, per, &fb(0), &u.filter, false);
        }
        Kind::Magnet => {
            // 吸经验那个开关没有（游戏里没有经验）
            l.toggle(3.0, B::PickupItems);
            l.filter(3.0, 44.0, n, per, &fb(1), &u.filter, false);
        }
        Kind::Feeding => {
            if adv {
                l.toggle(3.0, B::Hunger);
                l.toggle(21.0, B::Hurt);
                l.filter(3.0, 44.0, n, per, &full(0), &u.filter, false);
            } else {
                l.filter(3.0, 24.0, n, per, &[B::Type(0)], &u.filter, false);
            }
        }
        Kind::Compacting => {
            l.toggle(3.0, B::Compact);
            l.toggle(21.0, B::WorkInGui);
            l.filter(3.0, 44.0, n, per, &fb(0), &u.filter, false);
        }
        Kind::Void => {
            l.toggle(3.0, B::WorkInGui);
            l.toggle(21.0, B::VoidType);
            l.filter(3.0, 44.0, n, per, &fb(0), &u.filter, false);
        }
        Kind::Restock => {
            l.filter(3.0, 24.0, n, per, &fb(1), &u.filter, false);
        }
        Kind::Deposit => {
            l.filter(3.0, 24.0, n, per, &fb(2), &u.filter, false);
        }
        Kind::Refill => {
            l.filter(3.0, 24.0, n, per, &[], &u.filter, false);
        }
        Kind::ToolSwapper => {
            l.toggle(3.0, B::SwapWeapon);
            l.toggle(21.0, B::ToolMode);
            l.filter(3.0, 44.0, n, per, &full(0), &u.filter, false);
        }
        Kind::Inception => l.toggle(3.0, B::Order),
        Kind::Smelting => l.cook(3.0, 24.0),
        Kind::AutoSmelting => {
            // 位置在建页时按非标签模式的高定死（21 + 两行）
            l.filter(3.0, 24.0, n, per, &full(0), &u.filter, false);
            let cy = 24.0 + 21.0 + 36.0 + 3.0;
            l.cook(3.0, cy);
            l.filter(3.0, cy + 54.0 + 4.0, 4, 4, &[], &u.fuel, true);
        }
        Kind::Crafting => {
            l.toggle(3.0, B::ShiftTarget);
            l.toggle(21.0, B::RefillGrid);
            for i in 0..9 {
                l.slots.push((x + 4.0 + (i % 3) as f32 * 18.0, y + 45.0 + (i / 3) as f32 * 18.0, S::Real(i)));
            }
            l.slots.push((x + 22.0, y + 116.0, S::Result));
            (l.w, l.h) = (63.0, 142.0);
        }
        Kind::Stonecutter => {
            l.toggle(3.0, B::ShiftTarget);
            l.toggle(21.0, B::RefillInput);
            let (cx, cy) = (x + 3.0, y + 46.0);
            l.cutter = Some((cx, cy));
            l.slots.push((cx + 25.0, cy + 1.0, S::Real(0)));
            l.slots.push((cx + 25.0, cy + 87.0, S::Result));
            l.grow(cx, cy, 81.0, 108.0);
        }
        Kind::Anvil => {
            l.slots.push((x + 4.0, y + 43.0, S::Real(0)));
            l.slots.push((x + 42.0, y + 43.0, S::Real(1)));
            l.slots.push((x + 80.0, y + 43.0, S::Result));
            (l.w, l.h) = (103.0, 92.0);
        }
        Kind::Tank => {
            for (i, (dx, dy)) in [(4.0, 25.0), (25.0, 25.0), (4.0, 57.0), (25.0, 57.0)].into_iter().enumerate() {
                l.slots.push((x + dx, y + dy, S::Real(i)));
            }
            (l.w, l.h) = (48.0, 80.0);
        }
        Kind::Stack | Kind::Everlasting => {}
    }
    l.w = l.w.max(21.0);
    l.h = l.h.max(24.0);
    l
}

/// 关着的标签被打开的那页整个盖住了就不画（SettingsTabControl.isNotCovered）。
fn hidden(open: Option<(f32, f32)>, y: f32) -> bool {
    open.is_some_and(|(top, bottom)| !(bottom < y + 24.0 || top > y))
}

fn open_rect(scr: &Screen, lv: &Level) -> Option<(Tab, L)> {
    let t = open_tab(scr, lv)?;
    let l = layout(&t, &lv.upgrades[t.u]);
    Some((t, l))
}

// ---------------------------------------------------------------- 按钮的样子和动作

fn ck(k: &str) -> String {
    format!("gui.sophisticatedcore.upgrades.buttons.{k}")
}

fn bk(k: &str) -> String {
    format!("gui.sophisticatedbackpacks.upgrades.buttons.{k}")
}

/// (图标在 icons.png 的位置, 提示的键)。
fn look(b: B, u: &Upgrade<Stack>) -> ((f32, f32), String) {
    let f = &u.filter;
    let pick = |i: usize, l: &[((f32, f32), String)]| l[i.min(l.len() - 1)].clone();
    match b {
        B::Type(0) => pick(if f.allow { 0 } else { 1 }, &[((0.0, 0.0), ck("allow")), ((16.0, 0.0), ck("block"))]),
        B::Type(ty) => {
            let third = f.by_storage && ty == 1 || f.by_inventory && ty == 2;
            let i = if third {
                2
            } else if f.allow {
                0
            } else {
                1
            };
            let last = if ty == 1 { ((80.0, 16.0), bk("match_backpack_contents")) } else { ((64.0, 16.0), bk("deposit_filter_type_inventory")) };
            pick(i, &[((0.0, 0.0), bk("allow")), ((16.0, 0.0), bk("block")), last])
        }
        B::Primary => pick(f.primary as usize, &[((48.0, 16.0), ck("match_item")), ((32.0, 16.0), ck("match_mod")), ((64.0, 0.0), ck("match_tags"))]),
        B::Durability => pick(!f.durability as usize, &[((0.0, 16.0), ck("match_durability")), ((16.0, 16.0), ck("ignore_durability"))]),
        B::Nbt => pick(!f.components as usize, &[((32.0, 0.0), ck("match_nbt")), ((48.0, 0.0), ck("ignore_nbt"))]),
        B::AddTag => ((96.0, 32.0), ck("add_tag")),
        B::RemoveTag => ((112.0, 32.0), ck("remove_tag")),
        B::AnyTag => pick(!f.any_tag as usize, &[((0.0, 80.0), ck("match_any_tag")), ((16.0, 80.0), ck("match_all_tags"))]),
        B::Direction => pick(u.num(num::DIR) as usize, &[((0.0, 32.0), ck("direction_both")), ((16.0, 32.0), ck("direction_input")), ((32.0, 32.0), ck("direction_output"))]),
        B::PickupItems => pick(u.flag(flag::NO_PICKUP) as usize, &[((128.0, 48.0), ck("pickup_items")), ((144.0, 48.0), ck("do_not_pickup_items"))]),
        B::Hunger => pick(u.num(num::HUNGER) as usize, &[((128.0, 0.0), ck("hunger_level_any")), ((112.0, 0.0), ck("hunger_level_half")), ((96.0, 0.0), ck("hunger_level_full"))]),
        B::Hurt => pick(u.flag(flag::NO_HURT) as usize, &[((96.0, 16.0), ck("feed_immediately_when_hurt")), ((112.0, 16.0), ck("do_not_consider_health"))]),
        B::Compact => pick(!u.flag(flag::COMPACT_ANY) as usize, &[((80.0, 32.0), ck("compact_anything")), ((80.0, 48.0), ck("compact_only_uncraftable"))]),
        B::WorkInGui => pick(!u.flag(flag::WORK_IN_GUI) as usize, &[((0.0, 48.0), ck("works_in_gui")), ((16.0, 48.0), ck("only_automatic"))]),
        B::VoidType => pick(u.num(num::VOID) as usize, &[((208.0, 16.0), ck("void_always")), ((224.0, 16.0), ck("void_slot_overflow")), ((112.0, 96.0), ck("void_storage_overflow"))]),
        B::ShiftTarget => pick(u.flag(flag::SHIFT_INV) as usize, &[((32.0, 48.0), bk("shift_click_into_backpack")), ((48.0, 48.0), bk("shift_click_into_inventory"))]),
        B::RefillGrid => pick(!u.flag(flag::REFILL) as usize, &[((32.0, 112.0), bk("refill_crafting_grid")), ((48.0, 112.0), bk("do_not_refill_crafting_grid"))]),
        B::RefillInput => pick(!u.flag(flag::REFILL) as usize, &[((64.0, 112.0), bk("refill_input")), ((80.0, 112.0), bk("do_not_refill_input"))]),
        B::SwapWeapon => pick(u.flag(flag::NO_SWAP_WEAPON) as usize, &[((32.0, 64.0), bk("swap_weapon")), ((48.0, 64.0), bk("do_not_swap_weapon"))]),
        B::ToolMode => pick(u.num(num::TOOL) as usize, &[((64.0, 64.0), bk("swap_tools")), ((80.0, 64.0), bk("only_swap_for_tools")), ((96.0, 64.0), bk("do_not_swap_tools"))]),
        B::Order => pick(u.flag(flag::INCEPTED_FIRST) as usize, &[((48.0, 32.0), bk("inventory_order_main_first")), ((64.0, 32.0), bk("inventory_order_incepted_first"))]),
    }
}

/// 一条提示：第一行白，换行后的和 .detail 灰（TranslationHelper.getTranslatedLines）。
fn key_lines(g: &Gui, key: &str) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = g.tr(key).split('\n').enumerate().map(|(i, s)| (s.to_string(), if i == 0 { WHITE } else { GRAY })).collect();
    let d = format!("{key}.detail");
    let t = g.tr(&d);
    if t != d {
        out.extend(t.split('\n').map(|s| (s.to_string(), GRAY)));
    }
    out
}

/// 标签显示成原版的样子（minecraft:xxx）。
fn tag_name(t: &str) -> String {
    if t.contains(':') { t.to_string() } else { format!("minecraft:{t}") }
}

/// 挑标签的东西身上还没加进来的标签（排好序）。
fn tags_to_add(pick: Slot, f: &Filter<Stack>) -> Vec<&'static str> {
    let Some(s) = pick else { return Vec::new() };
    let mut t: Vec<&'static str> = bp::item_tags(s.id).into_iter().filter(|t| !f.tags.iter().any(|x| x == t)).collect();
    t.sort();
    t
}

/// 点按钮。加、删标签要带上选中的是哪个。
fn press(scr: &mut Screen, p: &mut Port, b: B, tab: &Tab, out: &mut Vec<Out>) {
    let f = &p.game().lv.upgrades[tab.u].filter;
    match b {
        B::AddTag => {
            let add = tags_to_add(scr.tab.tag_pick, f);
            if let Some(t) = add.get(scr.tab.tag_add.min(add.len().saturating_sub(1))) {
                let t = t.to_string();
                scr.tab.tag_add = 0;
                scr.send(p, PackAct::AddTag(t), out);
            }
        }
        B::RemoveTag => {
            let (k, n) = (scr.tab.tag_rem, f.tags.len());
            if k < n {
                scr.tab.tag_rem = k.min((n - 1).saturating_sub(1));
                scr.send(p, PackAct::RemoveTag(k), out);
            }
        }
        b => scr.send(p, PackAct::Press(b), out),
    }
}

// ---------------------------------------------------------------- 给 Screen 用的

/// 页里第几个格子在权威一侧叫什么。挑标签的那格只在界面里有。
pub fn cell(scr: &Screen, lv: &Level, t: usize) -> Option<Cell> {
    match open_rect(scr, lv)?.1.slots.get(t)?.2 {
        S::Filter(i) => Some(Cell::Filter(i)),
        S::Fuel(i) => Some(Cell::Fuel(i)),
        S::Real(k) => Some(Cell::Real(k)),
        S::Result => Some(Cell::Result),
        S::Tag => None,
    }
}

/// Shift 点页里的格子。
pub fn quick_move(scr: &mut Screen, p: &mut Port, t: usize, out: &mut Vec<Out>) {
    match cell(scr, &p.game().lv, t) {
        Some(c) => {
            scr.send(p, PackAct::Quick(c), out);
            after(scr, p, c);
        }
        None => scr.tab.tag_pick = None,
    }
}

/// 点页里的格子。
pub fn click(scr: &mut Screen, p: &mut Port, t: usize, right: bool, out: &mut Vec<Out>) {
    match cell(scr, &p.game().lv, t) {
        Some(c) => {
            scr.send(p, PackAct::Click(c, right), out);
            if c == Cell::Real(0) {
                scr.tab.name = None;
            }
            after(scr, p, c);
        }
        None => {
            scr.tab.tag_pick = p.inv().carried.map(|c| Stack { count: 1, ..c });
            scr.tab.tag_add = 0;
        }
    }
}

/// 点过以后，界面自己记着的跟着变：铁砧的东西拿走了重新填名字，切石的原料没了滚回顶上。
fn after(scr: &mut Screen, p: &Port, c: Cell) {
    let Some(t) = open_tab(scr, &p.game().lv) else { return };
    if p.game().lv.upgrades[t.u].slots.first().is_some_and(|s| s.is_some()) {
        return;
    }
    match t.f.kind {
        Kind::Anvil if c == Cell::Result => scr.tab.name = None,
        Kind::Stonecutter if matches!(c, Cell::Real(_)) => (scr.tab.cut_off, scr.tab.cut_slider) = (0, 0.0),
        _ => {}
    }
}

/// 关界面：补货正在改的那格先存下。
pub fn close(scr: &mut Screen, p: &mut Port, out: &mut Vec<Out>) {
    if let Some((i, v)) = scr.tab.refill.take() {
        scr.send(p, PackAct::Target(i, v), out);
    }
}

/// 鼠标下面是不是打开的页里的格子。
pub fn hit(scr: &Screen, lv: &Level, mx: f32, my: f32) -> Option<Hit> {
    let (_, l) = open_rect(scr, lv)?;
    l.slots.iter().position(|&(x, y, _)| on_slot(mx, my, x, y)).map(Hit::Tab)
}

/// 鼠标在不在标签（开着的整页、关着的小标签）上。
pub fn covers(scr: &Screen, lv: &Level, mx: f32, my: f32) -> bool {
    let open = open_rect(scr, lv);
    if let Some((_, l)) = &open
        && over(mx, my, l.x, l.y, l.w, l.h)
    {
        return true;
    }
    let span = open.as_ref().map(|(_, l)| (l.y, l.y + l.h));
    list(scr, lv).iter().any(|&(_, x, y)| !hidden(span, y) && over(mx, my, x, y, 21.0, 24.0))
}

pub fn typing(scr: &Screen) -> Option<[f32; 4]> {
    scr.tab.name_focus.then_some(scr.tab.name_rect)
}

/// 页上的按钮、滚轮、输入框、储罐。用掉了这个事件返回 true。
pub fn input(scr: &mut Screen, g: &mut Gui, p: &mut Port, e: In, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) -> bool {
    let (mx, my) = g.mouse;
    // 储罐那一列（不管开没开页）
    if let In::Up(0) = e
        && let Some(k) = tank_at(scr, &p.game().lv, mx, my)
    {
        if p.inv().carried.is_none_or(|c| c.count <= 1) {
            scr.send(p, PackAct::Tank(k), out);
            return true;
        }
        return false;
    }
    let Some((tab, l)) = open_rect(scr, &p.game().lv) else { return false };
    sync_name(scr, g, p, &tab, out);
    match e {
        In::Move => {
            // 补货：鼠标离开正在改的格子就存下
            if let Some((i, v)) = scr.tab.refill {
                let cur = l.slots.iter().find(|s| on_slot(mx, my, s.0, s.1)).map(|s| s.2);
                if cur != Some(S::Filter(i)) {
                    scr.send(p, PackAct::Target(i, v), out);
                    scr.tab.refill = None;
                }
            }
            if scr.tab.cut_drag
                && let Some((cx, cy)) = l.cutter
            {
                let n = cut_list(&p.game().lv.upgrades[tab.u]).len();
                let hidden_rows = (n.div_ceil(4) as i64 - 3).max(0) as f32;
                if hidden_rows > 0.0 {
                    let (sy, sh) = (cy + 22.0 + 1.0, 54.0);
                    let _ = cx;
                    scr.tab.cut_slider = ((my - sy - 7.5) / (sh - 15.0)).clamp(0.0, 1.0);
                    scr.tab.cut_off = ((scr.tab.cut_slider * hidden_rows + 0.5) as usize) * 4;
                }
                return true;
            }
            false
        }
        In::Up(_) => {
            let was = scr.tab.cut_drag;
            scr.tab.cut_drag = false;
            was
        }
        In::Down(b, _) => {
            // 起名框
            if tab.f.kind == Kind::Anvil {
                let [x, y, w, h] = name_box(&l);
                let on = over(mx, my, x, y, w, h) && p.game().lv.upgrades[tab.u].slots.first().copied().flatten().is_some();
                if on {
                    scr.tab.name_focus = true;
                    if let Some(n) = scr.tab.name.as_mut() {
                        n.2.focus();
                        n.2.click(g, mx - x, false);
                    }
                    return true;
                }
                scr.tab.name_focus = false;
            }
            for &(x, y, bt) in &l.btns {
                if b == 0 && over(mx, my, x, y, 18.0, 18.0) {
                    out.push(Out::Sound("ui.button.click"));
                    press(scr, p, bt, &tab, out);
                    return true;
                }
            }
            if let Some((cx, cy)) = l.cutter
                && cutter_down(scr, p, &tab, cx, cy, mx, my, out)
            {
                return true;
            }
            false
        }
        In::Wheel(d) => {
            // 加 / 删标签按钮上滚轮换选中的标签
            for &(x, y, bt) in &l.btns {
                if over(mx, my, x, y, 18.0, 18.0) {
                    let f = &p.game().lv.upgrades[tab.u].filter;
                    let step = |v: usize, n: usize| if n == 0 { 0 } else if d > 0.0 { (v + 1) % n } else { (v + n - 1) % n };
                    match bt {
                        B::AddTag => scr.tab.tag_add = step(scr.tab.tag_add, tags_to_add(scr.tab.tag_pick, f).len()),
                        B::RemoveTag => scr.tab.tag_rem = step(scr.tab.tag_rem, f.tags.len()),
                        _ => {}
                    }
                    return true;
                }
            }
            // 补货：滚轮改目标格（高级的才有）
            if tab.f.kind == Kind::Refill && tab.f.advanced {
                for &(x, y, w) in &l.slots {
                    if let S::Filter(i) = w
                        && on_slot(mx, my, x, y)
                    {
                        let u = &p.game().lv.upgrades[tab.u];
                        let cur = scr.tab.refill.filter(|r| r.0 == i).map_or(u.targets.get(i).copied().unwrap_or(0), |r| r.1);
                        let next = if d > 0.0 { (cur + 1) % 12 } else { (cur + 11) % 12 };
                        scr.tab.refill = Some((i, next));
                        return true;
                    }
                }
            }
            if let Some((cx, cy)) = l.cutter
                && over(mx, my, cx, cy, 81.0, 108.0)
            {
                let n = cut_list(&p.game().lv.upgrades[tab.u]).len();
                let hidden_rows = n.div_ceil(4) as i64 - 3;
                if hidden_rows > 0 {
                    let h = hidden_rows as f32;
                    scr.tab.cut_slider = (scr.tab.cut_slider - d / h).clamp(0.0, 1.0);
                    scr.tab.cut_off = ((scr.tab.cut_slider * h + 0.5) as usize) * 4;
                }
                return true;
            }
            false
        }
        In::Key(code, text, shift, ctrl) if scr.tab.name_focus => {
            if code == KeyCode::Escape {
                scr.tab.name_focus = false;
                return true;
            }
            if let Some(n) = scr.tab.name.as_mut() {
                match n.2.key(code, text, shift, ctrl, paste) {
                    Reply::Copy(t) | Reply::Cut(t) => out.push(Out::Copy(t)),
                    _ => {}
                }
                rename(scr, p, out);
            }
            true
        }
        In::Commit(t) if scr.tab.name_focus => {
            if let Some(n) = scr.tab.name.as_mut() {
                n.2.insert(t);
                n.2.preedit.clear();
                rename(scr, p, out);
            }
            true
        }
        In::Preedit(t) if scr.tab.name_focus => {
            if let Some(n) = scr.tab.name.as_mut() {
                n.2.preedit = t.to_string();
            }
            true
        }
        _ => false,
    }
}

/// 起的名字发过去，连同那件东西本来的名字。
fn rename(scr: &mut Screen, p: &mut Port, out: &mut Vec<Out>) {
    if let Some(text) = scr.tab.name.as_ref().map(|n| n.2.text()) {
        scr.send(p, PackAct::Name { text, plain: scr.tab.plain.clone() }, out);
    }
}

/// 铁砧第一格换了东西：框里填上它现在的名字（AnvilUpgradeContainer 的 nameChangeListener）。
fn sync_name(scr: &mut Screen, g: &Gui, p: &mut Port, tab: &Tab, out: &mut Vec<Out>) {
    if tab.f.kind != Kind::Anvil {
        return;
    }
    let u = &p.game().lv.upgrades[tab.u];
    let first = u.slots.first().copied().flatten();
    scr.tab.plain = first.map_or(String::new(), |s| g.item_name(s.id));
    let stale = scr.tab.name.as_ref().is_none_or(|n| n.0 != tab.u || n.1.map(|s| (s.id, s.title)) != first.map(|s| (s.id, s.title)));
    if stale {
        let text = match first {
            None => String::new(),
            Some(s) if !u.text.is_empty() && scr.tab.name.is_none() => {
                let _ = s;
                u.text.clone()
            }
            Some(s) => g.stack_name(&s),
        };
        let mut e = Edit::new(&text, 50);
        e.color = WHITE;
        scr.tab.name = Some((tab.u, first, e));
        if first.is_none() {
            scr.tab.name_focus = false;
        }
        rename(scr, p, out);
    }
}

fn name_box(l: &L) -> [f32; 4] {
    [l.x + 5.0, l.y + 25.0, 90.0, 14.0]
}

/// 切石能出的东西。
fn cut_list(u: &Upgrade<Stack>) -> &'static [Stack] {
    u.slots.first().copied().flatten().map_or(&[], |s| rules().cut(s.id))
}

#[allow(clippy::too_many_arguments)]
fn cutter_down(scr: &mut Screen, p: &mut Port, tab: &Tab, cx: f32, cy: f32, mx: f32, my: f32, out: &mut Vec<Out>) -> bool {
    let list = cut_list(&p.game().lv.upgrades[tab.u]);
    if list.is_empty() {
        return false;
    }
    let (lx, ly) = (cx + 1.0, cy + 22.0 + 1.0);
    for d in scr.tab.cut_off..(scr.tab.cut_off + 12).min(list.len()) {
        let v = d - scr.tab.cut_off;
        let (x, y) = (lx + (v % 4) as f32 * 16.0, ly + (v / 4) as f32 * 18.0);
        if over(mx, my, x, y, 16.0, 18.0) {
            scr.send(p, PackAct::Recipe(d as i64 + 1), out);
            out.push(Out::Sound("ui.stonecutter.select_recipe"));
            return true;
        }
    }
    if over(mx, my, lx + 67.0, cy + 23.0, 12.0, 54.0) {
        scr.tab.cut_drag = true;
        return true;
    }
    false
}

/// 鼠标在第几个储罐列上（右边占列的那个）。
fn tank_at(scr: &Screen, lv: &Level, mx: f32, my: f32) -> Option<usize> {
    columns(scr, lv).into_iter().find(|&(_, x, y, h)| over(mx, my, x + 9.0, y, 18.0, h)).map(|c| c.0)
}

/// 储罐列：(lv.upgrades 下标, x, y, 高)。
fn columns(scr: &Screen, lv: &Level) -> Vec<(usize, f32, f32, f32)> {
    let p = &lv.backpacks[scr.pack];
    if p.taken() == 0 {
        return Vec::new();
    }
    let bar = if scr.wide() { 6.0 } else { 0.0 };
    let mut x = scr.left + 7.0 + (scr.cols * 18) as f32 + bar;
    let y = scr.top + 17.0;
    let h = (scr.shown * 18) as f32;
    let mut out = Vec::new();
    for (_, s, f) in p.installed() {
        if f.kind != Kind::Tank {
            continue;
        }
        if let Some(u) = bp::upgrade_index(s.tag).filter(|&u| u < lv.upgrades.len()) {
            out.push((u, x, y, h));
            x += 36.0;
        }
    }
    out
}

/// 点标签图标：开 / 关这页（同一时间只开一页）；存储设置那个打开设置界面。
pub fn click_icon(scr: &mut Screen, p: &mut Port, mx: f32, my: f32, b: u16, out: &mut Vec<Out>) -> bool {
    if b != 0 {
        return false;
    }
    let lv = &p.game().lv;
    let span = open_rect(scr, lv).map(|(_, l)| (l.y, l.y + l.h));
    let cur = lv.backpacks[scr.pack].tab as usize;
    for (t, x, y) in list(scr, lv) {
        let is_open = t.is_some_and(|t| t.k + 1 == cur);
        if (!is_open && hidden(span, y)) || !over(mx, my, x + 1.0, y + 4.0, 16.0, 16.0) {
            continue;
        }
        out.push(Out::Sound("ui.button.click"));
        match t {
            None => scr.settings = Some(super::settings::State::new(&p.game().lv.backpacks[scr.pack])),
            Some(t) => {
                scr.send(p, PackAct::Tab(if is_open { 0 } else { t.k as u8 + 1 }), out);
                scr.tab = State::default();
            }
        }
        return true;
    }
    false
}

// ---------------------------------------------------------------- 画

pub(super) fn tab_bg(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    let Some(r) = g.tex(CTL) else { return };
    let half = (h / 2.0).floor();
    let second = h - half;
    cv.blit_sub(r, x, y, w, half, 256.0 - w, 0.0, w, half, WHITE);
    cv.blit_sub(r, x, y + half, w, second, 256.0 - w, 256.0 - second, w, second, WHITE);
    cv.blit_sub(r, x - 3.0, y, 3.0, h, 128.0, 256.0 - h, 3.0, h, WHITE);
}

fn slots_bg(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, cols: usize, rows: usize) {
    if cols == 0 || rows == 0 {
        return;
    }
    let Some(r) = g.tex(SLOTS) else { return };
    let (w, h) = ((cols * 18) as f32, (rows * 18) as f32);
    cv.blit_sub(r, x, y, w, h, 0.0, 0.0, w, h, WHITE);
}

/// GuiHelper.renderControlBackground：四个角各取一块。
fn control_bg(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, (u, v, tw, th): (f32, f32, f32, f32)) {
    let Some(r) = g.tex(CTL) else { return };
    let (hw, hh) = ((w / 2.0).floor(), (h / 2.0).floor());
    cv.blit_sub(r, x, y, hw, hh, u, v, hw, hh, WHITE);
    cv.blit_sub(r, x, y + hh, hw, hh, u, v + th - hh, hw, hh, WHITE);
    cv.blit_sub(r, x + hw, y, hw, hh, u + tw - hw, v, hw, hh, WHITE);
    cv.blit_sub(r, x + hw, y + hh, hw, hh, u + tw - hw, v + th - hh, hw, hh, WHITE);
}

fn ctl(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, u: f32, v: f32) {
    if let Some(r) = g.tex(CTL) {
        cv.blit_sub(r, x, y, w, h, u, v, w, h, WHITE);
    }
}

fn label_key(t: &Tab, g: &Gui) -> String {
    let n = sim::item::name(t.s.id).trim_end_matches("_upgrade").to_string();
    let b = format!("gui.sophisticatedbackpacks.upgrades.{n}");
    if g.tr(&b) != b { b } else { format!("gui.sophisticatedcore.upgrades.{n}") }
}

/// 关着的标签（在主框后面画）。
pub fn draw_closed(scr: &Screen, g: &mut Gui, cv: &mut Canvas, lv: &Level) {
    let span = open_rect(scr, lv).map(|(_, l)| (l.y, l.y + l.h));
    let cur = lv.backpacks[scr.pack].tab as usize;
    for (t, x, y) in list(scr, lv) {
        if t.is_some_and(|t| t.k + 1 == cur) || hidden(span, y) {
            continue;
        }
        tab_bg(g, cv, x, y, 21.0, 24.0);
        match t {
            None => {
                if let Some(r) = g.tex(ICONS) {
                    cv.blit_sub(r, x + 1.0, y + 4.0, 16.0, 16.0, 16.0, 96.0, 16.0, 16.0, WHITE);
                }
            }
            Some(t) => g.item(cv, t.s, x + 1.0, y + 4.0, 0.0),
        }
    }
}

/// 储罐列（TankInventoryControl）。
pub fn draw_columns(scr: &Screen, g: &mut Gui, cv: &mut Canvas, lv: &Level) {
    let cap = lv.tank_capacity(scr.pack).max(1) as f32;
    for (u, x, y, h) in columns(scr, lv) {
        let tx = x + 9.0;
        let half = h < 36.0;
        let top_h = if half { (h / 2.0).floor() } else { 18.0 };
        ctl(g, cv, tx, y, 18.0, top_h, 29.0, 30.0);
        let mut yo = 18.0;
        for _ in 0..((h - 36.0) / 18.0).max(0.0) as usize {
            ctl(g, cv, tx, y + yo, 18.0, 18.0, 29.0, 48.0);
            yo += 18.0;
        }
        let by = if half { y + (h / 2.0).floor() } else { y + yo };
        ctl(g, cv, tx, by, 18.0, top_h, 29.0, 66.0 + 18.0 - top_h);
        // 液体
        let t = &lv.upgrades[u];
        let amount = t.num(num::TANK) as f32;
        let level = ((h - 2.0) * (amount / cap)).floor();
        if amount > 0.0 && level > 0.0 {
            let (tex, tint) = match t.text.as_str() {
                "lava" => ("block/lava_still", WHITE),
                _ => ("block/water_still", 0xFF3F_76E4),
            };
            if let Some(r) = g.tex(tex) {
                let mut yy = y + 1.0 + h - 2.0 - level;
                let end = y + h - 1.0;
                while yy < end {
                    let hh = (end - yy).min(16.0);
                    cv.blit_sub(r, x + 10.0, yy, 16.0, hh, 0.0, 0.0, 16.0, hh, tint);
                    yy += hh;
                }
            }
        }
        let mut oy = 0.0;
        for _ in 0..(h / 18.0) as usize {
            ctl(g, cv, tx + 1.0, y + oy, 16.0, 18.0, 47.0, 30.0);
            oy += 18.0;
        }
    }
}

/// 打开着的那页（最后画，盖在别的上面）。
pub fn draw_open(scr: &mut Screen, g: &mut Gui, cv: &mut Canvas, _inv: &Inventory, lv: &Level) {
    let Some((tab, l)) = open_rect(scr, lv) else { return };
    let (mx, my) = g.mouse;
    let u = &lv.upgrades[tab.u];
    tab_bg(g, cv, l.x, l.y, l.w, l.h);
    g.item(cv, tab.s, l.x + 1.0, l.y + 4.0, 0.0);
    let label = g.tr(&label_key(&tab, g));
    let shown = truncate(g, &label, (l.w - 20.0 - 6.0).max(0.0));
    g.text(cv, &shown, l.x + 20.0, l.y + 8.0, LABEL, false);
    // 各控件的底
    for b in &l.boxes {
        if b.tags {
            let rows = b.n.div_ceil(b.per);
            let th = (rows.saturating_sub(1) * 18) as f32;
            slots_bg(g, cv, b.x, b.y + b.top + th, 1, 1);
            control_bg(g, cv, b.x, b.y + b.top, (b.per * 18) as f32, th, (29.0, 146.0, 66.0, 56.0));
            // 标签名（renderTagNames）
            let f = if b.fuel { &u.fuel } else { &u.filter };
            let max_lines = (th / 10.0) as usize;
            for (count, t) in f.tags.iter().enumerate() {
                let ty = b.y + 23.0 + count as f32 * 10.0;
                if f.tags.len() > max_lines && count + 1 == max_lines {
                    let more = (f.tags.len() - (max_lines - 1)).to_string();
                    let s = g.fill("gui.sophisticatedcore.upgrades.tag_list.tag_overflow", &[&more]);
                    g.text(cv, &s, b.x + 2.0, ty, 0xFFD3_D3D3, false);
                    break;
                }
                let name = tag_name(t);
                let ew = g.text_width("...");
                let name = if g.text_width(&name) > 68.0 { format!("...{}", tail(g, &name, 68.0 - ew)) } else { name };
                g.text(cv, &name, b.x + 2.0, ty, 0xFFF9_FFFE, false);
            }
        } else {
            let full = b.n / b.per;
            slots_bg(g, cv, b.x, b.y + b.top, b.per, full);
            slots_bg(g, cv, b.x, b.y + b.top + (full * 18) as f32, b.n % b.per, 1);
        }
    }
    if let Some((cx, cy)) = l.cook {
        ctl(g, cv, cx, cy, 68.0, 54.0, 29.0, 202.0);
        let total = u.num(num::COOK_TOTAL);
        if total > 0 {
            let p = (u.num(num::COOK) as f32 / total as f32).clamp(0.0, 1.0);
            let w = (22.0 * p).floor();
            ctl(g, cv, cx + 19.0, cy + 18.0, w, 16.0, 100.0, 239.0);
        }
        let bt = u.num(num::BURN_TOTAL);
        if bt > 0 && u.num(num::BURN) > 0 {
            let p = (u.num(num::BURN) as f32 / bt as f32).clamp(0.0, 1.0);
            let h = (14.0 * p).ceil();
            ctl(g, cv, cx + 1.0, cy + 20.0 + 14.0 - h, 14.0, h, 99.0, 225.0 + 14.0 - h);
        }
    }
    match tab.f.kind {
        Kind::Crafting => {
            slots_bg(g, cv, l.x + 3.0, l.y + 44.0, 3, 3);
            ctl(g, cv, l.x + 22.0, l.y + 101.0, 15.0, 8.0, 97.0, 216.0);
            ctl(g, cv, l.x + 17.0, l.y + 111.0, 26.0, 26.0, 71.0, 216.0);
        }
        Kind::Anvil => {
            for &(x, y, _) in &l.slots {
                slots_bg(g, cv, x - 1.0, y - 1.0, 1, 1);
            }
            let has = u.slots.first().copied().flatten().is_some();
            let [bx, by, bw, bh] = name_box(&l);
            ctl(g, cv, bx - 2.0, by - 2.0, bw + 4.0, bh + 2.0, 28.0, if has { 99.0 } else { 115.0 });
            ctl(g, cv, l.x + 25.0, l.y + 45.0, 13.0, 13.0, 113.0, 203.0);
            ctl(g, cv, l.x + 62.0, l.y + 44.0, 14.0, 15.0, 56.0, 221.0);
            if has && result(tab.f.kind, u, &scr.tab.plain).0.is_none() {
                ctl(g, cv, l.x + 62.0, l.y + 44.0, 15.0, 15.0, 113.0, 216.0);
            }
            scr.tab.name_rect = [bx, by, bw, bh];
            if let Some((_, _, e)) = scr.tab.name.as_mut() {
                let focus = scr.tab.name_focus;
                e.draw_bare(g, cv, [bx, by, bw, 8.0], focus, "");
            }
        }
        Kind::Tank => {
            for (dx, dy) in [(3.0, 24.0), (24.0, 24.0), (3.0, 56.0), (24.0, 56.0)] {
                slots_bg(g, cv, l.x + dx, l.y + dy, 1, 1);
            }
            ctl(g, cv, l.x + 4.0, l.y + 45.0, 15.0, 8.0, 97.0, 216.0);
            ctl(g, cv, l.x + 25.0, l.y + 45.0, 15.0, 8.0, 97.0, 216.0);
        }
        _ => {}
    }
    if let Some((cx, cy)) = l.cutter {
        draw_cutter(scr, g, cv, u, cx, cy, mx, my);
    }
    // 按钮
    for &(x, y, b) in &l.btns {
        let hov = over(mx, my, x, y, 18.0, 18.0);
        ctl(g, cv, x, y, 18.0, 18.0, if hov { 47.0 } else { 29.0 }, 0.0);
        let ((iu, iv), _) = look(b, u);
        if let Some(r) = g.tex(ICONS) {
            cv.blit_sub(r, x + 1.0, y + 1.0, 16.0, 16.0, iu, iv, 16.0, 16.0, WHITE);
        }
    }
    // 格子里的东西
    let res = result(tab.f.kind, u, &scr.tab.plain).0;
    for &(x, y, w) in &l.slots {
        let s = match w {
            S::Filter(i) => u.filter.items.get(i).copied().flatten(),
            S::Fuel(i) => u.fuel.items.get(i).copied().flatten(),
            S::Tag => scr.tab.tag_pick,
            S::Real(k) => u.slots.get(k).copied().flatten(),
            S::Result => res,
        };
        match s {
            Some(s) => g.item(cv, s, x, y, 0.0),
            None => {
                let empty = match (tab.f.kind, w) {
                    (Kind::Tank, S::Real(0)) => Some("item/sophisticated/empty_tank_input_slot"),
                    (Kind::Tank, S::Real(1)) => Some("item/sophisticated/empty_tank_output_slot"),
                    _ => None,
                };
                if let Some(e) = empty
                    && let Some(r) = g.tex(e)
                {
                    cv.blit(r, x, y, 16.0, 16.0);
                }
            }
        }
        if on_slot(mx, my, x, y) {
            cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
        }
    }
    // 补货目标的缩写
    if tab.f.kind == Kind::Refill && tab.f.advanced {
        for &(x, y, w) in &l.slots {
            if let S::Filter(i) = w
                && u.filter.items.get(i).copied().flatten().is_some()
            {
                let t = scr.tab.refill.filter(|r| r.0 == i).map_or(u.targets.get(i).copied().unwrap_or(0), |r| r.1);
                let a = acronym(g, t);
                g.text(cv, &a, x - 1.0 + 10.0, y - 1.0 + 2.0, 0xFF00_FF00, true);
            }
        }
    }
}

/// 从右边截到不超过宽度（plainSubstrByWidth 倒着取）。
fn tail(g: &mut Gui, s: &str, max: f32) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for c in chars.iter().rev() {
        let t = format!("{c}{out}");
        if g.text_width(&t) > max {
            break;
        }
        out = t;
    }
    out
}

fn refill_key(t: u8) -> &'static str {
    match t {
        0 => "any",
        1 => "main_hand",
        2 => "off_hand",
        _ => "hotbar",
    }
}

fn acronym(g: &Gui, t: u8) -> String {
    if t >= 3 { (t - 2).to_string() } else { g.tr(&format!("gui.sophisticatedbackpacks.upgrades.refill.target_slot.{}", refill_key(t))) }
}

fn target_desc(g: &Gui, t: u8) -> String {
    if t >= 3 {
        g.fill("gui.sophisticatedbackpacks.upgrades.refill.target_slot.hotbar.tooltip", &[&(t - 2).to_string()])
    } else {
        g.tr(&format!("gui.sophisticatedbackpacks.upgrades.refill.target_slot.{}.tooltip", refill_key(t)))
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cutter(scr: &Screen, g: &mut Gui, cv: &mut Canvas, u: &Upgrade<Stack>, cx: f32, cy: f32, mx: f32, my: f32) {
    slots_bg(g, cv, cx + 24.0, cy, 1, 1);
    ctl(g, cv, cx, cy + 22.0, 66.0, 56.0, 29.0, 146.0);
    ctl(g, cv, cx + 67.0, cy + 22.0, 14.0, 56.0, 96.0, 146.0);
    ctl(g, cv, cx + 20.0, cy + 82.0, 26.0, 26.0, 71.0, 216.0);
    let list = cut_list(u);
    let can = list.len() > 12;
    let slider = (scr.tab.cut_slider * 39.0).floor();
    ctl(g, cv, cx + 68.0, cy + 23.0 + slider, 12.0, 15.0, if can { 29.0 } else { 41.0 }, 131.0);
    let sel = u.num(num::RECIPE) as usize;
    let (lx, ly) = (cx + 1.0, cy + 22.0);
    for d in scr.tab.cut_off..(scr.tab.cut_off + 12).min(list.len()) {
        let v = d - scr.tab.cut_off;
        let (x, y) = (lx + (v % 4) as f32 * 16.0, ly + (v / 4) as f32 * 18.0 + 2.0);
        let bgv = if d + 1 == sel {
            166.0
        } else if mx >= x && my >= y && mx < x + 16.0 && my < y + 18.0 {
            184.0
        } else {
            148.0
        };
        ctl(g, cv, x, y - 1.0, 16.0, 18.0, 110.0, bgv);
        g.item(cv, Stack { count: 1, ..list[d] }, x, y, 0.0);
    }
}

/// 提示。画了返回 true。
pub fn tips(scr: &Screen, g: &mut Gui, cv: &mut Canvas, inv: &Inventory, lv: &Level) -> bool {
    let (mx, my) = g.mouse;
    // 储罐列
    for (u, x, y, h) in columns(scr, lv) {
        if over(mx, my, x + 10.0, y + 1.0, 16.0, h - 2.0) {
            let t = &lv.upgrades[u];
            let amount = t.num(num::TANK);
            let mut lines = Vec::new();
            if amount > 0 {
                lines.push((g.tr(&format!("block.minecraft.{}", t.text)), WHITE));
            }
            let fmt = |n: i64| {
                let s = n.to_string();
                let mut o = String::new();
                for (i, c) in s.chars().enumerate() {
                    if i > 0 && (s.len() - i) % 3 == 0 {
                        o.push(',');
                    }
                    o.push(c);
                }
                o
            };
            lines.push((g.fill("gui.sophisticatedcore.upgrades.tank.contents_tooltip", &[&fmt(amount), &fmt(lv.tank_capacity(scr.pack))]), WHITE));
            tooltip(g, cv, &lines, mx, my, false);
            return true;
        }
    }
    let open = open_rect(scr, lv);
    let span = open.as_ref().map(|(_, l)| (l.y, l.y + l.h));
    let cur = lv.backpacks[scr.pack].tab as usize;
    // 关着的标签
    for (t, x, y) in list(scr, lv) {
        if t.is_some_and(|t| t.k + 1 == cur) || span.is_some_and(|(top, bottom)| !(bottom < y || top > y)) {
            continue;
        }
        if over(mx, my, x, y, 21.0, 24.0) {
            let key = match &t {
                None => "gui.sophisticatedbackpacks.settings.tooltip".to_string(),
                Some(t) => format!("{}.tooltip", label_key(t, g)),
            };
            tooltip(g, cv, &[(g.tr(&key), WHITE)], mx, my, false);
            return true;
        }
    }
    let Some((tab, l)) = open else { return false };
    let u = &lv.upgrades[tab.u];
    // 标题被截断
    let label = g.tr(&label_key(&tab, g));
    let lw = (l.w - 26.0).max(0.0);
    if g.text_width(&label) > lw && over(mx, my, l.x + 20.0, l.y + 8.0, lw, 9.0) {
        tooltip(g, cv, &[(label, WHITE)], mx, my, false);
        return true;
    }
    // 按钮
    for &(x, y, b) in &l.btns {
        if !over(mx, my, x, y, 18.0, 18.0) {
            continue;
        }
        let (_, key) = look(b, u);
        let mut lines = key_lines(g, &key);
        let f = &u.filter;
        match b {
            B::AddTag => {
                if scr.tab.tag_pick.is_none() {
                    lines.push((g.tr(&ck("add_tag.no_item")), DARK_GRAY));
                } else {
                    let add = tags_to_add(scr.tab.tag_pick, f);
                    for (i, t) in add.iter().enumerate() {
                        lines.push(if i == scr.tab.tag_add { (format!("-> {}", tag_name(t)), 0xFF55_FF55) } else { (format!("> {}", tag_name(t)), GRAY) });
                    }
                    lines.push(if add.is_empty() { (g.tr(&ck("add_tag.no_additional_tags")), DARK_GRAY) } else { (g.tr(&ck("add_tag.controls")), DARK_GRAY) });
                }
            }
            B::RemoveTag => {
                if f.tags.is_empty() {
                    lines.push((g.tr(&ck("remove_tag.empty")), 0xFFFF_5555));
                } else {
                    for (i, t) in f.tags.iter().enumerate() {
                        lines.push(if i == scr.tab.tag_rem { (format!("-> {}", tag_name(t)), 0xFFFF_5555) } else { (format!("> {}", tag_name(t)), GRAY) });
                    }
                    lines.push((g.tr(&ck("remove_tag.controls")), DARK_GRAY));
                }
            }
            _ => {}
        }
        tooltip(g, cv, &lines, mx, my, false);
        return true;
    }
    // 标签表
    for b in &l.boxes {
        let rows = b.n.div_ceil(b.per);
        let th = (rows.saturating_sub(1) * 18) as f32;
        if b.tags && over(mx, my, b.x, b.y + b.top, (b.per * 18) as f32, th) {
            let f = if b.fuel { &u.fuel } else { &u.filter };
            let mut lines = vec![(g.tr("gui.sophisticatedcore.upgrades.tag_list.title"), WHITE)];
            if f.tags.is_empty() {
                lines.push((g.tr("gui.sophisticatedcore.upgrades.tag_list.empty"), DARK_GRAY));
            }
            lines.extend(f.tags.iter().map(|t| (format!("> {}", tag_name(t)), GRAY)));
            tooltip(g, cv, &lines, mx, my, false);
            return true;
        }
    }
    // 切石的配方
    if let Some((cx, cy)) = l.cutter {
        let list = cut_list(u);
        for d in scr.tab.cut_off..(scr.tab.cut_off + 12).min(list.len()) {
            let v = d - scr.tab.cut_off;
            let (x, y) = (cx + (v % 4) as f32 * 16.0, cy + 22.0 + (v / 4) as f32 * 18.0 + 2.0);
            if over(mx, my, x, y, 16.0, 18.0) {
                let lines = super::lines(g, lv, &list[d]);
                tooltip(g, cv, &lines, mx, my, true);
                return true;
            }
        }
    }
    // 格子
    if inv.carried.is_none() {
        let res = result(tab.f.kind, u, &scr.tab.plain).0;
        for &(x, y, w) in &l.slots {
            if !on_slot(mx, my, x, y) {
                continue;
            }
            let s = match w {
                S::Filter(i) => u.filter.items.get(i).copied().flatten(),
                S::Fuel(i) => u.fuel.items.get(i).copied().flatten(),
                S::Tag => scr.tab.tag_pick,
                S::Real(k) => u.slots.get(k).copied().flatten(),
                S::Result => res,
            };
            let mut lines = s.map(|s| super::lines(g, lv, &s)).unwrap_or_default();
            if let S::Filter(i) = w
                && tab.f.kind == Kind::Refill
                && tab.f.advanced
                && s.is_some()
            {
                let t = scr.tab.refill.filter(|r| r.0 == i).map_or(u.targets.get(i).copied().unwrap_or(0), |r| r.1);
                let d = target_desc(g, t);
                lines.push((g.fill("gui.sophisticatedbackpacks.upgrades.refill.target_slot.tooltip", &[&d]), GRAY));
                lines.push((g.tr("gui.sophisticatedbackpacks.upgrades.refill.scroll.tooltip"), GRAY));
            }
            if s.is_none() && tab.f.kind == Kind::Tank {
                let k = match w {
                    S::Real(0) => Some("tank_input"),
                    S::Real(1) => Some("tank_output"),
                    _ => None,
                };
                if let Some(k) = k {
                    lines.push((g.tr(&format!("gui.sophisticatedcore.upgrades.slots.{k}.tooltip")), WHITE));
                }
            }
            if !lines.is_empty() {
                tooltip(g, cv, &lines, mx, my, s.is_some());
                return true;
            }
        }
    }
    false
}

