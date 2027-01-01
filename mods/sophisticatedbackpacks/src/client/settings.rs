//! 背包的存储设置（BackpackSettingsScreen + BackpackSettingsTabControl）：主设置 / 物品展示 / 不整理 / 记忆四页。
//! 设置存在 Pack 里：开关在 Pack.flags，记忆格在 Pack.memory，不整理格在 Pack.no_sort，展示格在 Pack.display。
//! 和背包界面共用一个 Screen（同样的框、格子、滚动），格子按全部显示（没有搜索、没有储罐列）；
//! 点格子不拿东西，只给开着的那页选 / 不选（SettingsScreen.slotClicked，拖着也算）。
//! 没搬：主设置里切到“玩家设置”（模板、玩家级设置都没有，按钮只显示背包设置）、别的玩家能不能打开、存 / 读模板。

use super::screen::{CTL, Hit, ICONS, Screen, on_slot, over, truncate};
use super::tabs::tab_bg;
use super::app::Port;
use super::ui::{Canvas, Gui, In, Out};
use crate::menu::{NO_KEEP_SEARCH, NO_KEEP_TAB, PackAct, SHIFT_TAB, Setting};
use crate::packs::{Pack, Packs};
use modapi::client::screen::InventoryKey;
use modapi::{PlayerItems, Stack};
use std::time::Instant;

const WHITE: u32 = 0xFFFF_FFFF;
const GRAY: u32 = 0xFFAA_AAAA;
const LABEL: u32 = 0xFF40_4040;

/// DyeColor.getTextureDiffuseColor，按 DyeColor 的顺序。
const DYES: [u32; 16] = [
    0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97, 0x169C9C, 0x8932B8, 0x3C44AA, 0x835432, 0x5E7C16, 0xB02E26, 0x1D1D21,
];
/// 默认色：展示格 RED、不整理格 LIME。
const DISPLAY_BASE: u8 = 14;
const NO_SORT_BASE: u8 = 5;

fn display_dye(p: &Pack<Stack>) -> usize {
    ((p.display_color + DISPLAY_BASE) % 16) as usize
}

fn no_sort_dye(p: &Pack<Stack>) -> usize {
    ((p.no_sort_color + NO_SORT_BASE) % 16) as usize
}

/// 格子上要涂的颜色（ISlotColorCategory.getSlotColor：不整理、展示）。
pub fn overlay(p: &Pack<Stack>, i: usize) -> Vec<u32> {
    let mut out = Vec::new();
    let i = i as u16;
    if p.no_sort.contains(&i) {
        out.push(DYES[no_sort_dye(p)]);
    }
    if p.display.contains(&i) {
        out.push(DYES[display_dye(p)]);
    }
    out
}

/// 标签页：0 回到背包，1 主设置，2 物品展示，3 不整理，4 记忆（BackpackSettingsTabControl 的顺序）。
const TABS: usize = 5;
const MAIN: usize = 1;
const DISPLAY: usize = 2;
const NO_SORT: usize = 3;
const MEMORY: usize = 4;

/// 各页的图标（ICONS 里的坐标）。
const TAB_ICON: [(f32, f32); TABS] = [(64.0, 80.0), (64.0, 48.0), (112.0, 64.0), (32.0, 80.0), (128.0, 32.0)];

/// 打开时的大小（SettingsTabBase.updateOpenTabDimension：最远的控件 + 6）。
fn open_size(t: usize) -> (f32, f32) {
    match t {
        MAIN => (3.0 + 62.0 + 6.0, 46.0 + 18.0 + 6.0),
        DISPLAY => (3.0 + 72.0 + 6.0, 97.0 + 18.0 + 6.0),
        _ => (39.0 + 18.0 + 6.0, 24.0 + 18.0 + 6.0),
    }
}

fn tab_key(t: usize) -> &'static str {
    match t {
        MAIN => "gui.sophisticatedbackpacks.settings.backpack",
        DISPLAY => "gui.sophisticatedcore.settings.item_display",
        NO_SORT => "gui.sophisticatedcore.settings.no_sort",
        _ => "gui.sophisticatedcore.settings.memory",
    }
}

pub struct State {
    /// 开着的页（0 = 都收着）。
    open: usize,
    /// 物品展示页选中的格子（currentSelectedSlot）。
    cur: Option<usize>,
    /// 按着哪个键在格子上拖。
    held: Option<u16>,
    /// 预览（RotatablePreviewWidget）：现在的 (绕 X, 绕 Y)、从哪转、转到哪、什么时候开始转、拖着时上次鼠标位置。
    rot: [f32; 2],
    from: [f32; 2],
    to: [f32; 2],
    since: Instant,
    drag: Option<(f32, f32)>,
}

impl State {
    pub fn new(p: &Pack<Stack>) -> Self {
        Self {
            open: 0,
            cur: p.display.first().map(|&d| d as usize),
            held: None,
            rot: [30.0, 45.0],
            from: [30.0, 45.0],
            to: [30.0, 45.0],
            since: Instant::now(),
            drag: None,
        }
    }
}

/// 第 k 个标签在哪（StorageSettingsTabControlBase：从框右上 y+4 起一个比一个低 25）。
fn tab_pos(scr: &Screen, k: usize) -> (f32, f32) {
    (scr.left + scr.w, scr.top + 4.0 + k as f32 * 25.0)
}

/// 开着的页的框：(x, y, 宽, 高)。
fn open_rect(scr: &Screen, st: &State) -> Option<(f32, f32, f32, f32)> {
    (st.open > 0).then(|| {
        let (x, y) = tab_pos(scr, st.open);
        let (w, h) = open_size(st.open);
        (x, y, w.max(21.0), h)
    })
}

/// 关着的标签被开着的那页挡住了没有（SettingsTabControl.isNotCovered）：full = 画不画，否则 = 提示要不要。
fn covered(scr: &Screen, st: &State, k: usize, full: bool) -> bool {
    if k == 0 || k == st.open {
        return false;
    }
    let Some((_, oy, _, oh)) = open_rect(scr, st) else { return false };
    let (_, y) = tab_pos(scr, k);
    let (top, bottom) = (oy, oy + oh);
    if full { !(bottom < y + 24.0 || top > y) } else { !(bottom < y || top > y) }
}

/// 开着的页里的按钮：(编号, x, y, 宽, 高)。
fn buttons(scr: &Screen, st: &State) -> Vec<(u8, f32, f32, f32, f32)> {
    let Some((x, y, _, _)) = open_rect(scr, st) else { return Vec::new() };
    match st.open {
        MAIN => vec![(0, x + 3.0, y + 24.0, 62.0, 18.0), (1, x + 3.0, y + 46.0, 18.0, 18.0), (2, x + 21.0, y + 46.0, 18.0, 18.0), (3, x + 39.0, y + 46.0, 18.0, 18.0)],
        DISPLAY => {
            let by = y + 24.0 + 72.0 + 1.0;
            vec![(10, x + 3.0, by, 18.0, 18.0), (11, x + 21.0, by, 16.0, 16.0), (12, x + 39.0, by, 16.0, 16.0)]
        }
        NO_SORT => vec![(20, x + 3.0, y + 24.0, 18.0, 18.0), (21, x + 21.0, y + 24.0, 18.0, 18.0), (22, x + 39.0, y + 24.0, 18.0, 18.0)],
        _ => vec![(30, x + 3.0, y + 24.0, 18.0, 18.0), (31, x + 21.0, y + 24.0, 18.0, 18.0), (32, x + 39.0, y + 24.0, 18.0, 18.0)],
    }
}

/// 预览框（物品展示页 x+3, y+24，72×72）。
fn preview_rect(scr: &Screen, st: &State) -> Option<[f32; 4]> {
    let (x, y, _, _) = open_rect(scr, st).filter(|_| st.open == DISPLAY)?;
    Some([x + 3.0, y + 24.0, 72.0, 72.0])
}

pub fn hit(scr: &Screen, mx: f32, my: f32) -> Option<Hit> {
    for (v, &i) in scr.cells.iter().enumerate() {
        if let Some((x, y)) = scr.cell_pos(v)
            && on_slot(mx, my, x, y)
        {
            return Some(Hit::Pack(i));
        }
    }
    (0..36)
        .find(|&i| {
            let (x, y) = scr.inv_pos(i);
            on_slot(mx, my, x, y)
        })
        .map(Hit::Inv)
}

/// 开着的页 + 标签挡住的地方（点在上面不算点格子）。
fn on_tabs(scr: &Screen, st: &State, mx: f32, my: f32) -> bool {
    if let Some((x, y, w, h)) = open_rect(scr, st)
        && over(mx, my, x, y, w, h)
    {
        return true;
    }
    (0..TABS).any(|k| {
        let (x, y) = tab_pos(scr, k);
        !covered(scr, st, k, true) && over(mx, my, x, y, 21.0, 24.0)
    })
}

// ---------------------------------------------------------------- 点格子

/// 开着的页对一格的处理（各 SettingsTab.handleSlotClick）。
fn slot_click(scr: &mut Screen, st: &mut State, p: &mut Port, i: usize, b: u16, out: &mut Vec<Out>) {
    let page = match st.open {
        DISPLAY => Setting::Display,
        NO_SORT => Setting::NoSort,
        MEMORY => Setting::Memory,
        _ => return,
    };
    let pack = scr.pack;
    let shown = |p: &Port| p.lv.backpacks[pack].display.clone();
    let had = shown(p).contains(&(i as u16));
    scr.send(p, PackAct::Setting(page, i, b), out);
    if page == Setting::Display {
        let now = shown(p);
        if b == 0 && now.contains(&(i as u16)) {
            st.cur = Some(i);
        } else if b == 1 && had && st.cur == Some(i) {
            st.cur = now.first().map(|&d| d as usize);
        }
    }
}

// ---------------------------------------------------------------- 输入

pub fn input(scr: &mut Screen, g: &mut Gui, port: &mut Port, e: In, out: &mut Vec<Out>) {
    let Some(mut st) = scr.settings.take() else { return };
    let (mx, my) = g.mouse;
    let pack = scr.pack;
    match e {
        In::Move => {
            if let Some((y0, s0)) = scr.bar {
                let p = &port.lv.backpacks[pack];
                let height = (scr.shown * 18) as f32;
                let maxs = scr.max_scroll(p);
                let barh = (height * height / scr.content(p)).clamp(32.0, height);
                let k = (maxs / (height - barh).max(1.0)).max(1.0);
                scr.scroll = (s0 + (my - y0) * k).clamp(0.0, maxs);
            }
            if let Some((ox, oy)) = st.drag {
                // RotatablePreviewWidget.mouseDragged：一像素两度
                st.rot[1] = (st.rot[1] + 2.0 * (mx - ox)) % 360.0;
                st.rot[0] = (st.rot[0] + 2.0 * (my - oy)) % 360.0;
                st.to = st.rot;
                st.since = Instant::now() - std::time::Duration::from_secs(2);
                st.drag = Some((mx, my));
            } else if let Some(b) = st.held
                && !on_tabs(scr, &st, mx, my)
                && let Some(Hit::Pack(i)) = hit(scr, mx, my)
            {
                slot_click(scr, &mut st, port, i, b, out);
            }
        }
        In::Down(b, _) => 'down: {
            let click = |out: &mut Vec<Out>| out.push(Out::Click);
            // 标签图标
            for k in 0..TABS {
                let (x, y) = tab_pos(scr, k);
                if covered(scr, &st, k, true) || !over(mx, my, x + 1.0, y + 4.0, 16.0, 16.0) {
                    continue;
                }
                if k == 0 {
                    if b <= 1 {
                        click(out);
                        scr.settings = None;
                        scr.scroll = 0.0;
                        return;
                    }
                } else if b == 0 {
                    click(out);
                    st.open = if st.open == k { 0 } else { k };
                    if st.open == DISPLAY {
                        st.cur = port.lv.backpacks[pack].display.first().map(|&d| d as usize);
                    }
                }
                break 'down;
            }
            // 开着的页里的按钮
            if b <= 1 {
                for (id, x, y, w, h) in buttons(scr, &st) {
                    if over(mx, my, x, y, w, h) {
                        if id != 0 {
                            click(out);
                            // 转、挪的是选中的那个，没选中不动
                            if !matches!(id, 11 | 12) || st.cur.is_some_and(|c| port.lv.backpacks[pack].display.contains(&(c as u16))) {
                                scr.send(port, PackAct::SettingButton(id, b), out);
                            }
                        }
                        break 'down;
                    }
                }
            }
            if let Some([px, py, pw, ph]) = preview_rect(scr, &st)
                && over(mx, my, px, py, pw, ph)
            {
                if b == 0 {
                    st.drag = Some((mx, my));
                }
                break 'down;
            }
            if on_tabs(scr, &st, mx, my) {
                break 'down;
            }
            // 滚动条
            if scr.wide() {
                let bx = scr.left + 7.0 + (scr.cols * 18) as f32;
                if over(mx, my, bx, scr.top + 17.0, 6.0, (scr.shown * 18) as f32) {
                    scr.bar = Some((my, scr.scroll));
                    break 'down;
                }
            }
            if let Some(Hit::Pack(i)) = hit(scr, mx, my) {
                slot_click(scr, &mut st, port, i, b, out);
                st.held = Some(b);
            }
        }
        In::Up(_) => {
            st.held = None;
            st.drag = None;
            scr.bar = None;
        }
        In::Wheel(d) => {
            let p = &port.lv.backpacks[pack];
            if scr.wide() && over(mx, my, scr.left + 7.0, scr.top + 17.0, (scr.cols * 18 + 6) as f32, (scr.shown * 18) as f32) {
                scr.scroll = (scr.scroll - d * 18.0).clamp(0.0, scr.max_scroll(p));
            }
        }
        In::Key(_, _, Some(InventoryKey::Inventory)) => out.push(Out::Close),
        _ => {}
    }
    scr.settings = Some(st);
}

// ---------------------------------------------------------------- 画

fn ctl(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, u: f32, v: f32) {
    cv.blit(CTL, x, y, w, h, u, v, WHITE);
}

fn icon(cv: &mut Canvas, x: f32, y: f32, u: f32, v: f32) {
    cv.blit(ICONS, x, y, 16.0, 16.0, u, v, WHITE);
}

/// 按钮的前景（没有就是 None：颜色按钮、上下文按钮自己画）。
fn fg(id: u8, p: &Pack<Stack>) -> Option<(f32, f32)> {
    Some(match id {
        1 => if p.flags & SHIFT_TAB != 0 { (80.0, 32.0) } else { (64.0, 96.0) },
        2 => if p.flags & NO_KEEP_TAB == 0 { (80.0, 80.0) } else { (80.0, 96.0) },
        3 => if p.flags & NO_KEEP_SEARCH == 0 { (208.0, 32.0) } else { (224.0, 32.0) },
        11 => (128.0, 64.0),
        12 => (96.0, 112.0),
        20 | 30 => (16.0, 80.0),
        21 | 31 => (48.0, 80.0),
        32 => if p.memory_nbt { (32.0, 0.0) } else { (48.0, 0.0) },
        _ => return None,
    })
}

fn button_tip(g: &Gui, id: u8, p: &Pack<Stack>) -> Vec<(String, u32)> {
    let sb = |k: &str| format!("gui.sophisticatedcore.settings.buttons.{k}");
    let two = |k: String| vec![(g.tr(&k), WHITE), (g.tr(&format!("{k}.tooltip")), GRAY)];
    let detail = |k: &str| {
        let mut v = vec![(g.tr(&sb(k)), WHITE)];
        v.extend(g.tr(&sb(&format!("{k}_detail"))).split('\n').map(|s| (s.to_string(), GRAY)));
        v
    };
    let on = |b: bool| if b { "on" } else { "off" };
    match id {
        0 => vec![
            (g.tr("gui.sophisticatedbackpacks.settings.buttons.context_backpack.tooltip"), WHITE),
            (g.tr("gui.sophisticatedbackpacks.settings.buttons.context_backpack.tooltip_detail"), GRAY),
        ],
        1 => two(sb(&format!("shift_click_open_tab.{}", on(p.flags & SHIFT_TAB != 0)))),
        2 => two(sb(&format!("keep_tab_open.{}", on(p.flags & NO_KEEP_TAB == 0)))),
        3 => two(sb(&format!("keep_search_phrase.{}", on(p.flags & NO_KEEP_SEARCH == 0)))),
        10 | 22 => detail("toggle_color"),
        11 => detail("rotate"),
        12 => detail("z_offset"),
        20 | 30 => vec![(g.tr(&sb("select_all_slots")), WHITE)],
        21 | 31 => vec![(g.tr(&sb("unselect_all_slots")), WHITE)],
        32 => vec![(g.tr(if p.memory_nbt { "gui.sophisticatedcore.upgrades.buttons.match_nbt" } else { "gui.sophisticatedcore.upgrades.buttons.ignore_nbt" }), WHITE)],
        _ => Vec::new(),
    }
}

/// 一页的提示：标题 + 说明（关着时 _detail，开着时 _open_detail）。
fn tab_tip(g: &Gui, k: usize, open: bool) -> Vec<(String, u32)> {
    match k {
        0 => vec![(g.tr("gui.sophisticatedbackpacks.back_to_backpack.tooltip"), WHITE)],
        MAIN => {
            if open {
                Vec::new()
            } else {
                vec![(g.tr("gui.sophisticatedbackpacks.settings.backpack.tooltip"), WHITE)]
            }
        }
        _ => {
            let base = format!("{}.tooltip", tab_key(k));
            let mut v = vec![(g.tr(&base), WHITE)];
            let d = format!("{base}{}", if open { "_open_detail" } else { "_detail" });
            v.extend(g.tr(&d).split('\n').map(|s| (s.to_string(), GRAY)));
            v
        }
    }
}

pub fn draw(scr: &mut Screen, g: &mut Gui, cv: &mut Canvas, inv: &PlayerItems, lv: &Packs, item: Stack) {
    let Some(mut st) = scr.settings.take() else { return };
    let (mx, my) = g.mouse;
    let p = &lv.backpacks[scr.pack];
    let (l, t) = (scr.left, scr.top);
    cv.gradient(0.0, 0.0, g.size.0, g.size.1, 0xC010_1010, 0xD010_1010);
    scr.draw_frame(g, cv, lv);
    // 关着的标签（开着的那页最后画在最上面）
    for k in 0..TABS {
        if k == st.open || covered(scr, &st, k, true) {
            continue;
        }
        let (x, y) = tab_pos(scr, k);
        tab_bg(cv, x, y, 21.0, 24.0);
        icon(cv, x + 1.0, y + 4.0, TAB_ICON[k].0, TAB_ICON[k].1);
    }
    let title = g.tr("gui.sophisticatedbackpacks.settings.title");
    g.text(cv, &title, l + 8.0, t + 6.0, LABEL, false);
    let inv_title = g.tr("container.inventory");
    g.text(cv, &inv_title, l + 8.0 + scr.inv_off, t + scr.h - 94.0, LABEL, false);
    // 背包格：记住的格子画记住的那种 + 记忆的罩子（MemorySettingsTab.getItemDisplayOverride / drawSlotStackOverlay）
    let blocked = |mx: f32, my: f32| on_tabs(scr, &st, mx, my);
    let mut hover: Option<Hit> = None;
    for (v, &i) in scr.cells.iter().enumerate() {
        let Some((x, y)) = scr.cell_pos(v) else { continue };
        let memo = p.memorized(i);
        match (memo.clone(), p.items[i].clone()) {
            (Some(m), _) => g.item(cv, Stack { count: 1, ..m }, x, y),
            (None, Some((s, n))) => scr.draw_cell(g, cv, s, n, x, y, None),
            _ => {}
        }
        if memo.is_some() {
            ctl(cv, x, y, 16.0, 16.0, 77.0, 0.0);
        }
        if st.open == DISPLAY && st.cur == Some(i) {
            ctl(cv, x - 4.0, y - 4.0, 24.0, 24.0, 93.0, 0.0);
        }
        if on_slot(mx, my, x, y) && !blocked(mx, my) {
            hover = Some(Hit::Pack(i));
            cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
        }
    }
    scr.draw_bar(cv, p);
    for i in 0..36 {
        let (x, y) = scr.inv_pos(i);
        if let Some(s) = inv.slots[i].clone() {
            g.item(cv, s, x, y);
        }
        if on_slot(mx, my, x, y) {
            hover = Some(Hit::Inv(i));
            cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
        }
    }
    // 开着的页
    if let Some((x, y, w, h)) = open_rect(scr, &st) {
        tab_bg(cv, x, y, w, h);
        icon(cv, x + 1.0, y + 4.0, TAB_ICON[st.open].0, TAB_ICON[st.open].1);
        let label = g.tr(tab_key(st.open));
        let shown = truncate(g, &label, (w - 26.0).max(0.0));
        g.text(cv, &shown, x + 20.0, y + 8.0, LABEL, false);
        if let Some(b) = preview_rect(scr, &st) {
            draw_preview(&mut st, g, cv, b, item);
        }
        for (id, bx, by, _, _) in buttons(scr, &st) {
            let hov = over(mx, my, bx, by, if id == 0 { 62.0 } else if matches!(id, 11 | 12) { 16.0 } else { 18.0 }, if matches!(id, 11 | 12) { 16.0 } else { 18.0 });
            if id == 0 {
                // ContextButton：左 16 + 中 14 + 中 14 + 右 16
                let (lu, mu) = if hov { (47.0, 49.0) } else { (29.0, 31.0) };
                ctl(cv, bx, by, 16.0, 18.0, lu, 0.0);
                ctl(cv, bx + 16.0, by, 14.0, 18.0, mu, 0.0);
                ctl(cv, bx + 30.0, by, 14.0, 18.0, mu, 0.0);
                ctl(cv, bx + 44.0, by, 16.0, 18.0, mu, 0.0);
                let s = g.tr("gui.sophisticatedbackpacks.settings.buttons.context_backpack");
                let sw = g.text_width(&s);
                g.text(cv, &s, (bx + 31.0 - sw / 2.0).floor(), by + 5.0, WHITE, true);
                continue;
            }
            ctl(cv, bx, by, 18.0, 18.0, if hov { 47.0 } else { 29.0 }, 0.0);
            match fg(id, p) {
                Some((u, v)) => icon(cv, bx + 1.0, by + 1.0, u, v),
                None => {
                    // ColorToggleButton：中间 12×12 涂上颜色
                    let dye = if id == 10 { display_dye(p) } else { no_sort_dye(p) };
                    cv.fill(bx + 3.0, by + 3.0, bx + 15.0, by + 15.0, DYES[dye] | 0xC800_0000);
                }
            }
        }
    }
    // 手上拿着的（设置界面拿不起东西，这里只是保险）
    if let Some(c) = inv.carried.clone() {
        g.item(cv, c, mx - 8.0, my - 8.0);
    }
    // 提示
    let tip = tips(scr, &st, g, lv, inv, hover);
    scr.settings = Some(st);
    if let Some(lines) = tip {
        g.tooltip(&lines);
    }
}

fn tips(scr: &Screen, st: &State, g: &mut Gui, lv: &Packs, inv: &PlayerItems, hover: Option<Hit>) -> Option<Vec<(String, u32)>> {
    let (mx, my) = g.mouse;
    let p = &lv.backpacks[scr.pack];
    if let Some(h) = hover {
        let s = match h {
            Hit::Pack(i) => p.items[i].clone().map(|c| c.0).or(p.memorized(i)),
            Hit::Inv(i) => inv.slots[i].clone(),
            _ => None,
        };
        return s.map(|s| g.lines(&s));
    }
    if let Some((x, y, w, _)) = open_rect(scr, st) {
        for (id, bx, by, bw, bh) in buttons(scr, st) {
            if over(mx, my, bx, by, bw, bh) {
                return Some(button_tip(g, id, p));
            }
        }
        // isOpenTooltipVisible：图标那块
        if mx > x && my > y + 3.0 && mx < x + 18.0 && my < y + 21.0 {
            let v = tab_tip(g, st.open, true);
            return (!v.is_empty()).then_some(v);
        }
        let label = g.tr(tab_key(st.open));
        let lw = (w - 26.0).max(0.0);
        if g.text_width(&label) > lw && over(mx, my, x + 20.0, y + 8.0, lw, 9.0) {
            return Some(vec![(label, WHITE)]);
        }
    }
    for k in 0..TABS {
        if k == st.open || covered(scr, st, k, false) {
            continue;
        }
        let (x, y) = tab_pos(scr, k);
        if over(mx, my, x, y, 21.0, 24.0) {
            return Some(tab_tip(g, k, false));
        }
    }
    None
}

// ---------------------------------------------------------------- 预览

/// ItemDisplayPreview：黑底，背包（带正面展示的东西）按 (绕 X, 绕 Y + 180) 转着画，大小 (72 − 16) 像素；
/// 鼠标拖着转，松开后停在那。
fn draw_preview(st: &mut State, g: &mut Gui, cv: &mut Canvas, b: [f32; 4], s: Stack) {
    cv.fill(b[0], b[1], b[0] + b[2], b[1] + b[3], 0xFF00_0000);
    // updateRotations：1 秒 ease-in-out-cubic
    let t = st.since.elapsed().as_secs_f32();
    if t <= 1.0 && st.drag.is_none() {
        let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
        st.rot = [st.from[0] + (st.to[0] - st.from[0]) * e, st.from[1] + (st.to[1] - st.from[1]) * e];
    } else if st.drag.is_none() {
        st.rot = st.to;
    }
    let r = [b[0] as i32, b[1] as i32, b[2] as i32];
    g.raw(|g| g.item_preview("sophisticatedbackpacks:display", &s, r, b[2] - 16.0, [st.rot[0], st.rot[1] + 180.0]));
}

impl Screen {
    /// 测试用：直接进设置界面、打开第 tab 页。
    pub fn test_settings(&mut self, lv: &Packs, tab: usize) {
        let mut st = State::new(&lv.backpacks[self.pack]);
        st.open = tab.min(TABS - 1);
        self.settings = Some(st);
    }
}
