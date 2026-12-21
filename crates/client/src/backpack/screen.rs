//! 背包界面：StorageScreenBase（画法、布局）+ StorageContainerMenuBase（点格子的规矩）+ BackpackScreen。
//! 格子数量是 u32（堆叠升级），所以不用通用的 gui::screen::Screen，自己管格子。

use super::Where;
use super::tabs;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::{Edit, Reply};
use crate::gui::screen::{SlotKey, stack_lines, tooltip};
use crate::guns::ui::{In, Out};
use crate::inventory::{Inventory, Slot, Stack, max_stack};
use sim::backpack::{self as bp, Pack, Refusal};
use sim::level::Level;
use std::time::Instant;
use winit::keyboard::KeyCode;
use world::BlockId;

pub const CTL: &str = "gui/sophisticated/gui_controls";
pub const ICONS: &str = "gui/sophisticated/icons";
const SLOTS: &str = "gui/sophisticated/slots_background";
const LABEL: u32 = 0xFF40_4040;

/// 鼠标下面是哪一格。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// 背包第几格。
    Pack(usize),
    /// 玩家物品栏第几格（0..9 快捷栏）。
    Inv(usize),
    /// 第几个升级格。
    Up(usize),
    /// 打开着的升级页里第几格（过滤格、熔炉格……）。
    Tab(usize),
}

pub struct Screen {
    pub at: Where,
    pub pack: usize,
    pub id: BlockId,
    pub(super) title: String,
    pub(super) creative: bool,
    // 布局（每帧按格子数、屏幕高重算）
    pub(super) cols: usize,
    pub(super) rows: usize,
    pub(super) shown: usize,
    pub(super) inv_off: f32,
    pub(super) bg: &'static str,
    pub w: f32,
    pub h: f32,
    pub left: f32,
    pub top: f32,
    /// 滚动了多少像素（InventoryScrollPanel 一格一格地滚）。
    pub(super) scroll: f32,
    /// 拖着滚动条：(按下时鼠标 y, 那时滚了多少)。
    pub(super) bar: Option<(f32, f32)>,
    pub(super) search: Edit,
    pub(super) focus: bool,
    pub(super) focus_at: Instant,
    /// 搜得到的格子（按显示顺序）。
    pub(super) cells: Vec<usize>,
    /// 拿着东西按下后拖过的格子（QUICK_CRAFT）。
    pub(super) drag: Option<(u16, Vec<Hit>)>,
    pub(super) last: Option<(Instant, Hit, u16)>,
    pub(super) double: bool,
    pub(super) last_moved: Slot,
    /// 升级格不让换：(什么时候, 提示, 标红的升级格, 标红的格子)。
    pub(super) error: Option<(Instant, String, Vec<usize>, Vec<usize>)>,
    /// 刚被拒的（提示文字要 Gui 翻译，下一帧画的时候填上）。
    pub(super) pending: Option<Refusal>,
    /// 升级页自己的状态（输入框、滚动……）。
    pub tab: tabs::State,
    /// 开着存储设置界面（SettingsScreen）。
    pub(super) settings: Option<super::settings::State>,
}

/// 原版 CountAbbreviator.abbreviate(count, 4)。
pub fn abbreviate(n: u32) -> String {
    let group = |n: u64| {
        let s = n.to_string();
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if i > 0 && (s.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        out
    };
    let digits = (n.max(1) as f64).log10() as u32 + 1;
    if digits <= 4 {
        return group(n as u64);
    }
    let exp = (digits - 4) / 3 + 1;
    let suffix = ["k", "m", "b"][exp as usize - 1];
    let div = n as f64 / 1000f64.powi(exp as i32);
    let whole = digits - exp * 3;
    let prec = 4 - 1 - whole as i32;
    let num = if whole > 3 || prec == 0 {
        group(div as u64)
    } else {
        let p = 10f64.powi(prec);
        format!("{:.*}", prec as usize, (div * p).floor() / p)
    };
    format!("{num}{suffix}")
}

pub(super) fn over(mx: f32, my: f32, x: f32, y: f32, w: f32, h: f32) -> bool {
    mx >= x && my >= y && mx < x + w && my < y + h
}

/// AbstractContainerScreen.isHovering：格子四周各多算 1 像素。
pub(super) fn on_slot(mx: f32, my: f32, x: f32, y: f32) -> bool {
    mx >= x - 1.0 && mx < x + 17.0 && my >= y - 1.0 && my < y + 17.0
}

impl Screen {
    pub fn new(at: Where, pack: usize, id: BlockId, title: String, creative: bool, lv: &Level) -> Self {
        let p = &lv.backpacks[pack];
        let mut s = Self {
            at,
            pack,
            id,
            title,
            creative,
            cols: 9,
            rows: 1,
            shown: 1,
            inv_off: 0.0,
            bg: "gui/sophisticated/storage_background_9",
            w: 176.0,
            h: 132.0,
            left: 0.0,
            top: 0.0,
            scroll: 0.0,
            bar: None,
            search: Edit::new(&p.search, 50),
            focus: false,
            focus_at: Instant::now() - std::time::Duration::from_secs(1),
            cells: Vec::new(),
            drag: None,
            last: None,
            double: false,
            last_moved: None,
            error: None,
            pending: None,
            tab: tabs::State::default(),
            settings: None,
        };
        s.search.color = 0xFFBB_BBBB;
        s
    }

    /// 打开的背包还在不在原处（被扔了、换了就关界面）。
    pub fn still_there(&self, inv: &Inventory, lv: &Level) -> bool {
        match self.at {
            Where::Block(p) => lv.backpack_block(p).is_some_and(|s| bp::pack_index(s.tag) == Some(self.pack)),
            w => w.get(inv).is_some_and(|s| bp::is_backpack(s.id) && bp::pack_index(s.tag) == Some(self.pack)),
        }
    }

    /// 打开的背包在物品栏哪一格：那格锁住，不能拿、不能换（addStorageItemSafeSlot）。
    pub(super) fn locked(&self) -> Option<usize> {
        match self.at {
            Where::Main(i) => Some(i),
            _ => None,
        }
    }

    // ------------------------------------------------------------ 布局

    /// updateDimensionsAndSlotPositions。
    pub fn layout(&mut self, g: &Gui, lv: &Level) {
        let p = &lv.backpacks[self.pack];
        let n = p.items.len();
        let base = p.base_cols();
        self.rows = p.rows();
        let settings = self.settings.is_some();
        // 设置界面不画储罐列，一行就是背包本来的格数
        self.cols = if settings { base } else { base - p.taken() };
        self.rows = if settings { p.active().div_ceil(base) } else { self.rows };
        let fit = ((g.size.1 as i32 - 114) / 18).max(1) as usize;
        self.shown = fit.min(self.rows);
        let regular = n <= 81;
        self.w = (base * 18 + 14) as f32;
        self.h = (114 + self.shown * 18) as f32;
        let wide = self.shown < self.rows;
        self.inv_off = match (regular, wide) {
            (true, false) => 0.0,
            (true, true) => 3.0,
            (false, false) => 27.0,
            (false, true) => 30.0,
        };
        self.bg = match (regular, wide) {
            (true, false) => "gui/sophisticated/storage_background_9",
            (true, true) => "gui/sophisticated/storage_background_9_wider",
            (false, false) => "gui/sophisticated/storage_background_12",
            (false, true) => "gui/sophisticated/storage_background_12_wider",
        };
        if wide {
            self.w += 6.0;
        }
        self.left = ((g.size.0 - self.w) / 2.0).floor();
        self.top = ((g.size.1 - self.h) / 2.0).floor();
        // 搜索
        let text = self.search.text();
        let terms: Vec<String> = text.split_whitespace().map(|t| t.to_lowercase()).collect();
        self.cells.clear();
        for i in 0..p.active() {
            let ok = settings
                || terms.is_empty()
                || p.items[i].is_some_and(|(s, _)| {
                    terms.iter().all(|t| {
                        if let Some(m) = t.strip_prefix('@') {
                            bp::origin(s.id).contains(m)
                        } else if let Some(k) = t.strip_prefix('#') {
                            stack_lines(g, &s).iter().any(|l| l.0.to_lowercase().contains(k))
                        } else {
                            g.stack_name(&s).to_lowercase().contains(t.as_str())
                        }
                    })
                });
            if ok {
                self.cells.push(i);
            }
        }
        let max = self.max_scroll(p);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    pub(super) fn wide(&self) -> bool {
        self.shown < self.rows
    }

    /// 滚动内容多高：getContentHeight 按全部格子算（不管搜索）。
    pub(super) fn content(&self, p: &Pack<Stack>) -> f32 {
        (p.active().div_ceil(self.cols.max(1)) * 18) as f32
    }

    pub(super) fn max_scroll(&self, p: &Pack<Stack>) -> f32 {
        if self.wide() { (self.content(p) - (self.shown * 18) as f32).max(0.0) } else { 0.0 }
    }

    /// 第 v 个显示的格子画在哪（屏幕坐标）；滚出去的 None。
    pub(super) fn cell_pos(&self, v: usize) -> Option<(f32, f32)> {
        let row = v / self.cols.max(1);
        let first = (self.scroll / 18.0) as usize;
        if row < first || row >= first + self.shown {
            return None;
        }
        Some((self.left + 8.0 + (v % self.cols) as f32 * 18.0, self.top + 18.0 + (row - first) as f32 * 18.0))
    }

    fn inv_label_y(&self) -> f32 {
        self.h - 94.0
    }

    pub(super) fn inv_pos(&self, i: usize) -> (f32, f32) {
        let x0 = self.left + self.inv_off + 8.0;
        let y0 = self.top + self.inv_label_y() + 12.0;
        if i < 9 { (x0 + i as f32 * 18.0, y0 + 58.0) } else { (x0 + ((i - 9) % 9) as f32 * 18.0, y0 + ((i - 9) / 9) as f32 * 18.0) }
    }

    fn up_pos(&self, k: usize) -> (f32, f32) {
        (self.left - 15.0, self.top + 6.0 + k as f32 * 16.0)
    }

    fn sort_pos(&self) -> (f32, f32) {
        (self.left + self.w - 31.0, self.top + 4.0)
    }

    fn transfer_pos(&self, to_inv: bool) -> (f32, f32) {
        (self.left + self.inv_off + 8.0 + if to_inv { 149.0 } else { 137.0 }, self.top + self.inv_label_y() - 2.0)
    }

    /// 搜索框（展开时的位置、宽度）：x 7 起到整理按钮前 1 像素。
    fn search_full(&self) -> [f32; 4] {
        let x0 = self.left + 7.0;
        let x1 = self.sort_pos().0 - 1.0;
        [x0, self.top + 5.0, x1 - x0, 10.0]
    }

    /// 搜索框现在的样子（SearchBox.renderBg：没在搜、没字时缩成 10 宽，200 毫秒缓动）。
    fn search_rect(&self) -> [f32; 4] {
        let [x, y, w, h] = self.search_full();
        let open = self.focus || !self.search.text().is_empty();
        let t = (self.focus_at.elapsed().as_secs_f32() / 0.2).min(1.0);
        let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
        let cur = if self.focus || !open {
            if self.focus { 10.0 + (w - 10.0) * e } else { w - (w - 10.0) * e }
        } else {
            w
        };
        let cur = cur.clamp(10.0, w);
        [x + w - cur, y, cur, h]
    }

    /// 升级栏开关：哪些格子有。
    fn switches(&self, p: &Pack<Stack>) -> Vec<usize> {
        p.installed().filter(|u| Pack::can_disable(u.2.kind)).map(|u| u.0).collect()
    }

    // ------------------------------------------------------------ 找格子

    pub fn hit(&self, lv: &Level, mx: f32, my: f32) -> Option<Hit> {
        let p = &lv.backpacks[self.pack];
        if let Some(h) = tabs::hit(self, lv, mx, my) {
            return Some(h);
        }
        for k in 0..p.upgrades.len() {
            let (x, y) = self.up_pos(k);
            if on_slot(mx, my, x, y) {
                return Some(Hit::Up(k));
            }
        }
        for (v, &i) in self.cells.iter().enumerate() {
            if let Some((x, y)) = self.cell_pos(v)
                && on_slot(mx, my, x, y)
            {
                return Some(Hit::Pack(i));
            }
        }
        (0..36).find(|&i| {
            let (x, y) = self.inv_pos(i);
            on_slot(mx, my, x, y)
        })
        .map(Hit::Inv)
    }

    /// 点在界面外面（扔东西）：主框、升级栏、标签页都不算外面。
    fn outside(&self, lv: &Level, mx: f32, my: f32) -> bool {
        let p = &lv.backpacks[self.pack];
        let main = over(mx, my, self.left, self.top, self.w, self.h);
        let ups = !p.upgrades.is_empty() && over(mx, my, self.left - 25.0, self.top, 29.0, 6.0 + p.upgrades.len() as f32 * 16.0 + 7.0);
        !main && !ups && !tabs::covers(self, lv, mx, my)
    }

    // ------------------------------------------------------------ 东西进出

    fn may_place(&self, lv: &Level, i: usize, s: &Stack) -> bool {
        let p = &lv.backpacks[self.pack];
        i < p.active() && p.slot_accepts(i, s) && p.allowed(s, lv.has_inception(s))
    }

    /// 放进玩家物品栏（mergeItemStack 反着来：先快捷栏 8→0、再背包 35→9；先叠再空格）。返回剩下的。
    pub(super) fn merge_inv(&self, inv: &mut Inventory, s: Stack, mut n: u32) -> u32 {
        let order: Vec<usize> = (0..9).rev().chain((9..36).rev()).filter(|&i| Some(i) != self.locked()).collect();
        let max = max_stack(s.id) as u32;
        for &i in &order {
            if n == 0 {
                break;
            }
            if let Some(d) = inv.items[i]
                && d.same(&s)
                && (d.count as u32) < max
            {
                let k = (max - d.count as u32).min(n);
                inv.items[i] = d.with(d.count + k as u8);
                n -= k;
            }
        }
        for &i in &order {
            if n == 0 {
                break;
            }
            if inv.items[i].is_none() {
                let k = max.min(n);
                inv.items[i] = s.with(k as u8);
                n -= k;
            }
        }
        n
    }

    /// 往背包里放（不管格子，整个背包）：守着递归升级的规矩。返回剩下的。
    pub(super) fn merge_pack(&self, lv: &mut Level, s: Stack, n: u32) -> u32 {
        if !lv.backpacks[self.pack].allowed(&s, lv.has_inception(&s)) {
            return n;
        }
        lv.backpacks[self.pack].insert(s, n)
    }

    fn quick_move(&mut self, lv: &mut Level, inv: &mut Inventory, h: Hit) {
        match h {
            Hit::Pack(i) => {
                let Some((s, n)) = lv.backpacks[self.pack].items[i] else { return };
                let left = self.merge_inv(inv, s, n);
                lv.backpacks[self.pack].items[i] = (left > 0).then_some((s, left));
                self.last_moved = Some(s);
            }
            Hit::Inv(i) => {
                if Some(i) == self.locked() {
                    return;
                }
                let Some(s) = inv.items[i] else { return };
                self.last_moved = Some(s);
                // 升级卡先往升级格放
                if bp::upgrade_info(s.id).is_some() {
                    let p = &lv.backpacks[self.pack];
                    let free: Vec<usize> = (0..p.upgrades.len()).filter(|&k| p.upgrades[k].is_none()).collect();
                    for k in free {
                        if self.set_upgrade(lv, k, Some(s.with(1).unwrap())) {
                            inv.items[i] = s.with(s.count - 1);
                            return;
                        }
                    }
                }
                if tabs::shift_first(self, lv) && tabs::merge(self, lv, inv, i) {
                    return;
                }
                let left = self.merge_pack(lv, s, s.count as u32);
                inv.items[i] = s.with(left as u8);
                if left == s.count as u32 {
                    tabs::merge(self, lv, inv, i);
                }
            }
            Hit::Up(k) => {
                let Some(s) = lv.backpacks[self.pack].upgrades[k] else { return };
                if self.merge_inv(inv, s, 1) == 0 {
                    if !self.set_upgrade(lv, k, None) {
                        // 不让拿：退回去
                        self.take_back(inv, s);
                    }
                }
            }
            Hit::Tab(t) => tabs::quick_move(self, lv, inv, t),
        }
    }

    /// 刚放进物品栏的一个东西拿回来（升级格不让拿时）。
    pub(super) fn take_back(&self, inv: &mut Inventory, s: Stack) {
        for i in (0..36).rev() {
            if inv.items[i].is_some_and(|d| d.same(&s)) {
                inv.items[i] = inv.items[i].and_then(|d| d.with(d.count - 1));
                return;
            }
        }
    }

    /// 换升级格里的东西：先看行不行（不行就记下错误、返回 false），行的话换上、刷新样子。
    pub(super) fn set_upgrade(&mut self, lv: &mut Level, k: usize, new: Option<Stack>) -> bool {
        if let Some(n) = new
            && bp::upgrade_info(n.id).is_none()
        {
            return false;
        }
        match lv.upgrade_change(self.pack, k, new) {
            Ok(()) => {
                // 新装上的卡第一次有自己的设置（编号写进 tag，拿下来也跟着走）
                let mut new = new;
                if let Some(s) = new.as_mut() {
                    lv.upgrade_of(s);
                }
                let p = &mut lv.backpacks[self.pack];
                let old = p.upgrades[k];
                p.upgrades[k] = new;
                if old.is_some() && old.map(|s| s.id) != new.map(|s| s.id) && p.tab as usize == k + 1 {
                    p.tab = 0;
                }
                lv.refresh_look(self.pack);
                self.error = None;
                true
            }
            Err(r) => {
                self.refuse(r);
                false
            }
        }
    }

    pub(super) fn refuse(&mut self, r: Refusal) {
        self.error = Some((Instant::now(), String::new(), r.ups.clone(), r.cells.clone()));
        self.pending = Some(r);
    }

    // ------------------------------------------------------------ 点格子（clicked / doClick）

    fn click(&mut self, lv: &mut Level, inv: &mut Inventory, h: Hit, button: u16, out: &mut Vec<Out>) {
        let right = button == 1;
        match h {
            Hit::Tab(t) => tabs::click(self, lv, inv, t, button, out),
            Hit::Up(k) => {
                let slot = lv.backpacks[self.pack].upgrades[k];
                match inv.carried {
                    // 降级转换卡（StackUpgradeConversionItem）在本引擎没有，略过
                    Some(c) if bp::upgrade_info(c.id).is_some() => {
                        if slot.is_none() {
                            if self.set_upgrade(lv, k, c.with(1)) {
                                inv.carried = c.with(c.count - 1);
                            }
                        } else if c.count == 1 && self.set_upgrade(lv, k, Some(c)) {
                            inv.carried = slot;
                        }
                    }
                    None => {
                        if let Some(s) = slot
                            && self.set_upgrade(lv, k, None)
                        {
                            inv.carried = Some(s);
                        }
                    }
                    _ => {}
                }
            }
            Hit::Pack(i) => {
                let cell = lv.backpacks[self.pack].items[i];
                match (inv.carried, cell) {
                    (None, Some((s, n))) => {
                        let mut k = n.min(max_stack(s.id) as u32);
                        if right {
                            k = k / 2 + k % 2;
                        }
                        lv.backpacks[self.pack].take(i, k);
                        inv.carried = s.with(k as u8);
                    }
                    (None, None) => {}
                    (Some(c), None) => {
                        if self.may_place(lv, i, &c) {
                            let want = if right { 1 } else { c.count as u32 };
                            let left = lv.backpacks[self.pack].put(i, c, want);
                            inv.carried = c.with(c.count - (want - left) as u8);
                        }
                    }
                    (Some(c), Some((s, n))) => {
                        if self.may_place(lv, i, &c) {
                            if s.same(&Stack { count: s.count, ..c }) {
                                let want = if right { 1 } else { c.count as u32 };
                                let left = lv.backpacks[self.pack].put(i, c, want);
                                inv.carried = c.with(c.count - (want - left) as u8);
                            } else if c.count as u32 <= lv.backpacks[self.pack].stack_limit(c.id) && n <= max_stack(s.id) as u32 {
                                lv.backpacks[self.pack].items[i] = Some((Stack { count: 1, ..c }, c.count as u32));
                                inv.carried = s.with(n as u8);
                            }
                        } else if s.same(&Stack { count: s.count, ..c }) {
                            let k = n.min(max_stack(c.id).saturating_sub(c.count) as u32);
                            lv.backpacks[self.pack].take(i, k);
                            inv.carried = c.with(c.count + k as u8);
                        }
                    }
                }
            }
            Hit::Inv(i) => {
                if Some(i) == self.locked() {
                    return;
                }
                let slot = &mut inv.items[i];
                match (inv.carried, *slot) {
                    (None, Some(s)) => {
                        let k = if right { s.count.div_ceil(2) } else { s.count };
                        inv.carried = s.with(k);
                        *slot = s.with(s.count - k);
                    }
                    (Some(c), None) => {
                        let k = if right { 1 } else { c.count };
                        *slot = c.with(k);
                        inv.carried = c.with(c.count - k);
                    }
                    (Some(c), Some(s)) if s.same(&c) => {
                        let room = s.max().saturating_sub(s.count);
                        let k = if right { 1.min(room) } else { c.count.min(room) };
                        *slot = s.with(s.count + k);
                        inv.carried = c.with(c.count - k);
                    }
                    (Some(c), Some(s)) => {
                        *slot = Some(c);
                        inv.carried = Some(s);
                    }
                    (None, None) => {}
                }
            }
        }
        let _ = out;
    }

    /// 双击收集（PICKUP_ALL）：先收不满的格子，再收满的；背包格、物品栏、升级格。
    fn collect(&mut self, lv: &mut Level, inv: &mut Inventory) {
        let Some(c) = inv.carried else { return };
        let max = c.max();
        let mut have = c.count;
        for pass in 0..2 {
            for i in 0..lv.backpacks[self.pack].active() {
                if have >= max {
                    break;
                }
                if let Some((s, n)) = lv.backpacks[self.pack].items[i]
                    && s.same(&Stack { count: s.count, ..c })
                    && (pass == 1 || n != max as u32)
                {
                    let k = n.min((max - have) as u32);
                    lv.backpacks[self.pack].take(i, k);
                    have += k as u8;
                }
            }
            for i in (9..36).chain(0..9) {
                if have >= max || Some(i) == self.locked() {
                    continue;
                }
                if let Some(s) = inv.items[i]
                    && s.same(&c)
                    && (pass == 1 || s.count != s.max())
                {
                    let k = s.count.min(max - have);
                    inv.items[i] = s.with(s.count - k);
                    have += k;
                }
            }
        }
        inv.carried = c.with(have);
    }

    /// Shift + 双击：同一边（背包 / 物品栏）里和刚才挪的一样的全挪过去（handleQuickMoveAll）。
    fn move_all(&mut self, lv: &mut Level, inv: &mut Inventory, h: Hit) {
        let Some(m) = self.last_moved else { return };
        let same = |s: &Stack| s.same(&Stack { count: s.count, ..m });
        match h {
            Hit::Pack(_) => {
                for i in 0..lv.backpacks[self.pack].active() {
                    if lv.backpacks[self.pack].items[i].is_some_and(|(s, _)| same(&s)) {
                        self.quick_move(lv, inv, Hit::Pack(i));
                    }
                }
            }
            Hit::Inv(_) => {
                for i in (9..36).chain(0..9) {
                    if inv.items[i].is_some_and(|s| same(&s)) {
                        self.quick_move(lv, inv, Hit::Inv(i));
                    }
                }
            }
            _ => {}
        }
        self.last_moved = Some(m);
    }

    /// 拖着分东西（QUICK_CRAFT）松手：一格时当普通点击；多格时平分（左键）/ 每格一个（右键）/ 每格一组（中键，创造）。
    fn finish_drag(&mut self, lv: &mut Level, inv: &mut Inventory, out: &mut Vec<Out>) {
        let Some((button, slots)) = self.drag.take() else { return };
        let Some(c) = inv.carried else { return };
        if slots.len() == 1 {
            return self.click(lv, inv, slots[0], button, out);
        }
        if slots.is_empty() {
            return;
        }
        let per = match button {
            0 => (c.count as usize / slots.len()) as u32,
            1 => 1,
            _ => c.max() as u32,
        };
        let mut left = c.count;
        for h in slots {
            match h {
                Hit::Pack(i) => {
                    let cell = lv.backpacks[self.pack].items[i];
                    let have = cell.map_or(0, |c| c.1);
                    let limit = lv.backpacks[self.pack].stack_limit(c.id);
                    let k = per.min(limit.saturating_sub(have)).min(if button == 2 { per } else { left as u32 });
                    lv.backpacks[self.pack].put(i, c, k);
                    if button != 2 {
                        left -= k as u8;
                    }
                }
                Hit::Inv(i) => {
                    let have = inv.items[i].map_or(0, |s| s.count as u32);
                    let k = per.min(c.max() as u32 - have).min(if button == 2 { per } else { left as u32 });
                    inv.items[i] = c.with((have + k) as u8);
                    if button != 2 {
                        left -= k as u8;
                    }
                }
                _ => {}
            }
        }
        if button != 2 {
            inv.carried = c.with(left);
        }
    }

    fn can_drag_to(&self, lv: &Level, inv: &Inventory, h: Hit, c: &Stack) -> bool {
        match h {
            Hit::Pack(i) => {
                self.may_place(lv, i, c) && lv.backpacks[self.pack].items[i].is_none_or(|(s, _)| s.same(&Stack { count: s.count, ..*c }))
            }
            Hit::Inv(i) => Some(i) != self.locked() && inv.items[i].is_none_or(|s| s.same(c)),
            _ => false,
        }
    }

    // ------------------------------------------------------------ 按钮

    fn sort(&mut self, g: &Gui, lv: &mut Level) {
        lv.backpacks[self.pack].sort(&|s| g.stack_name(s));
    }

    /// 物品栏 → 背包（TransferItemsPayload：只搬背包部分 9..36，不搬快捷栏）；filter = 只搬背包里已经有的。
    fn to_pack(&mut self, lv: &mut Level, inv: &mut Inventory, filter: bool) {
        for i in 9..36 {
            if Some(i) == self.locked() {
                continue;
            }
            let Some(s) = inv.items[i] else { continue };
            if filter && lv.backpacks[self.pack].count(&s) == 0 {
                continue;
            }
            let left = self.merge_pack(lv, s, s.count as u32);
            inv.items[i] = s.with(left as u8);
        }
    }

    /// 背包 → 物品栏：不筛选时只往 9..36 放（mergeIntoPlayerInventory(…, 9)），筛选时从 0 起、只搬物品栏里已经有的。
    fn to_inv(&mut self, lv: &mut Level, inv: &mut Inventory, filter: bool) {
        let have: Vec<Stack> = (0..36).filter_map(|i| inv.items[i]).collect();
        let start = if filter { 0 } else { 9 };
        for i in 0..lv.backpacks[self.pack].active() {
            let Some((s, n)) = lv.backpacks[self.pack].items[i] else { continue };
            if filter && !have.iter().any(|h| h.same(&Stack { count: h.count, ..s })) {
                continue;
            }
            let max = max_stack(s.id) as u32;
            let mut n2 = n;
            let mut empty = Vec::new();
            for j in start..36 {
                if Some(j) == self.locked() {
                    continue;
                }
                match inv.items[j] {
                    None => empty.push(j),
                    Some(d) if d.same(&Stack { count: d.count, ..s }) && n2 > 0 => {
                        let k = (max - d.count as u32).min(n2);
                        inv.items[j] = d.with(d.count + k as u8);
                        n2 -= k;
                    }
                    _ => {}
                }
            }
            for j in empty {
                if n2 == 0 {
                    break;
                }
                let k = max.min(n2);
                inv.items[j] = s.with(k as u8);
                n2 -= k;
            }
            lv.backpacks[self.pack].items[i] = (n2 > 0).then_some((s, n2));
        }
    }

    fn toggle(&mut self, lv: &mut Level, k: usize) {
        let Some(mut s) = lv.backpacks[self.pack].upgrades[k] else { return };
        if let Some(u) = lv.upgrade_of(&mut s) {
            lv.upgrades[u].off = !lv.upgrades[u].off;
        }
        lv.backpacks[self.pack].upgrades[k] = Some(s);
    }

    // ------------------------------------------------------------ 输入

    pub fn typing(&self) -> Option<[f32; 4]> {
        if self.settings.is_some() {
            return None;
        }
        if self.focus { Some(self.search_full()) } else { tabs::typing(self) }
    }

    pub fn input(&mut self, g: &mut Gui, inv: &mut Inventory, lv: &mut Level, e: In, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        self.layout(g, lv);
        if self.settings.is_some() {
            return super::settings::input(self, g, inv, lv, e, out);
        }
        let (mx, my) = g.mouse;
        if tabs::input(self, g, inv, lv, e, paste, out) {
            return;
        }
        match e {
            In::Move => {
                if let Some((y0, s0)) = self.bar {
                    let p = &lv.backpacks[self.pack];
                    let height = (self.shown * 18) as f32;
                    let maxs = self.max_scroll(p);
                    let barh = (height * height / self.content(p)).clamp(32.0, height);
                    let k = (maxs / (height - barh).max(1.0)).max(1.0);
                    self.scroll = (s0 + (my - y0) * k).clamp(0.0, maxs);
                }
                if let (Some((b, slots)), Some(c)) = (self.drag.as_ref(), inv.carried)
                    && let Some(h) = self.hit(lv, mx, my)
                    && !slots.contains(&h)
                    && (c.count as usize > slots.len() || *b == 2)
                    && self.can_drag_to(lv, inv, h, &c)
                {
                    self.drag.as_mut().unwrap().1.push(h);
                }
            }
            In::Down(b, shift) => self.mouse_down(g, lv, inv, mx, my, b, shift, out),
            In::Up(b) => {
                self.bar = None;
                if self.drag.as_ref().is_some_and(|d| d.0 == b) {
                    self.finish_drag(lv, inv, out);
                }
                if self.double && b == 0 {
                    self.double = false;
                    if let Some(h) = self.hit(lv, mx, my) {
                        if g.shift && inv.carried.is_none() {
                            self.move_all(lv, inv, h);
                        } else if inv.carried.is_some() {
                            self.collect(lv, inv);
                        }
                    }
                }
            }
            In::Wheel(d) => {
                let p = &lv.backpacks[self.pack];
                if self.wide() && over(mx, my, self.left + 7.0, self.top + 17.0, (self.cols * 18 + 6) as f32, (self.shown * 18) as f32) {
                    self.scroll = (self.scroll - d * 18.0).clamp(0.0, self.max_scroll(p));
                }
            }
            In::Key(code, text, shift, ctrl) => {
                if self.focus {
                    if code == KeyCode::Escape {
                        self.set_focus(false);
                        return;
                    }
                    match self.search.key(code, text, shift, ctrl, paste) {
                        Reply::Changed | Reply::Cut(_) => self.on_search(lv),
                        Reply::Copy(t) => out.push(Out::Copy(t)),
                        _ => {}
                    }
                    if let Reply::Cut(t) = self.search.key(KeyCode::F24, None, false, false, paste) {
                        out.push(Out::Copy(t));
                    }
                }
            }
            In::Commit(t) if self.focus => {
                self.search.insert(t);
                self.search.preedit.clear();
                self.on_search(lv);
            }
            In::Preedit(t) if self.focus => self.search.preedit = t.to_string(),
            _ => {}
        }
    }

    pub(super) fn set_focus(&mut self, on: bool) {
        if self.focus != on {
            self.focus_at = Instant::now();
        }
        self.focus = on;
        self.search.color = if on { 0xFFFF_FFFF } else { 0xFFBB_BBBB };
        if on {
            self.search.focus();
        }
    }

    fn on_search(&mut self, lv: &mut Level) {
        self.scroll = 0.0;
        lv.backpacks[self.pack].search = self.search.text();
    }

    #[allow(clippy::too_many_arguments)]
    fn mouse_down(&mut self, g: &mut Gui, lv: &mut Level, inv: &mut Inventory, mx: f32, my: f32, b: u16, shift: bool, out: &mut Vec<Out>) {
        // 搜索框：左键开始搜，右键清空
        let [sx, sy, sw, sh] = self.search_rect();
        if over(mx, my, sx, sy, sw, sh) {
            if b == 0 {
                self.set_focus(true);
                self.search.click(g, mx - sx - 1.0, false);
            } else if b == 1 {
                self.search = Edit::new("", 50);
                self.set_focus(self.focus);
                self.on_search(lv);
            }
            return;
        }
        if self.focus {
            self.set_focus(false);
        }
        let click = |out: &mut Vec<Out>| out.push(Out::Sound("ui.button.click"));
        // 整理、整理方式
        let (ox, oy) = self.sort_pos();
        if b == 0 && over(mx, my, ox, oy, 12.0, 12.0) {
            click(out);
            return self.sort(g, lv);
        }
        if b == 0 && over(mx, my, ox + 12.0, oy, 12.0, 12.0) {
            click(out);
            let p = &mut lv.backpacks[self.pack];
            p.sort_by = (p.sort_by + 1) % 4;
            return;
        }
        // 转移按钮：不按 Shift = 只转背包里已经有的
        for to_inv in [false, true] {
            let (x, y) = self.transfer_pos(to_inv);
            if b == 0 && over(mx, my, x, y, 12.0, 12.0) {
                click(out);
                if to_inv { self.to_inv(lv, inv, !shift) } else { self.to_pack(lv, inv, !shift) }
                return;
            }
        }
        // 升级开关
        for k in self.switches(&lv.backpacks[self.pack]) {
            if over(mx, my, self.left - 22.0, self.top + 8.0 + k as f32 * 16.0, 6.0, 12.0) {
                click(out);
                return self.toggle(lv, k);
            }
        }
        // 滚动条
        if self.wide() {
            let bx = self.left + 7.0 + (self.cols * 18) as f32;
            if over(mx, my, bx, self.top + 17.0, 6.0, (self.shown * 18) as f32) {
                self.bar = Some((my, self.scroll));
                return;
            }
        }
        // 标签页图标（点存储设置进设置界面：手上拿着的先放回物品栏）
        if tabs::click_icon(self, lv, mx, my, b, out) {
            if self.settings.is_some() {
                self.scroll = 0.0;
                self.drag = None;
                if let Some(s) = inv.carried.take() {
                    let left = inv.add(s, false);
                    out.extend(s.with(left).map(Out::Throw));
                }
            }
            return;
        }
        let hit = self.hit(lv, mx, my);
        let Some(h) = hit else {
            if self.outside(lv, mx, my)
                && let Some(c) = inv.carried
            {
                let k = if b == 0 { c.count } else { 1 };
                out.extend(c.with(k).map(Out::Throw));
                inv.carried = c.with(c.count - k);
            }
            return;
        };
        // 双击
        let now = Instant::now();
        self.double = b == 0 && self.last.is_some_and(|(t, lh, lb)| lh == h && lb == b && now.duration_since(t).as_millis() < 250);
        self.last = Some((now, h, b));
        if self.double {
            return;
        }
        // Shift + Ctrl 左键背包格：整格（超过一组的也）搬进物品栏（TransferFullSlotPayload）
        if let Hit::Pack(_) = h
            && shift
            && g.ctrl
            && b == 0
        {
            return self.quick_move(lv, inv, h);
        }
        match inv.carried {
            Some(_) if matches!(h, Hit::Pack(_) | Hit::Inv(_)) && b <= 1 || b == 2 && self.creative && inv.carried.is_some() => {
                self.drag = Some((b, vec![h]));
            }
            _ if b == 2 => {
                if self.creative && inv.carried.is_none() {
                    let s = match h {
                        Hit::Pack(i) => lv.backpacks[self.pack].items[i].map(|c| c.0),
                        Hit::Inv(i) => inv.items[i],
                        _ => None,
                    };
                    inv.carried = s.and_then(|s| s.with(s.max()));
                }
            }
            None if shift => self.quick_move(lv, inv, h),
            _ => self.click(lv, inv, h, b, out),
        }
    }

    /// 物品栏数字键、扔、副手（SWAP / THROW）。
    pub fn key_slot(&mut self, g: &Gui, lv: &mut Level, inv: &mut Inventory, key: SlotKey, ctrl: bool, out: &mut Vec<Out>) {
        let (mx, my) = g.mouse;
        if self.settings.is_some() {
            return;
        }
        let Some(h) = self.hit(lv, mx, my) else { return };
        if inv.carried.is_some() {
            return;
        }
        match key {
            SlotKey::Drop => {
                let s = match h {
                    Hit::Pack(i) => {
                        let Some((s, n)) = lv.backpacks[self.pack].items[i] else { return };
                        let k = if ctrl { n.min(max_stack(s.id) as u32) } else { 1 };
                        lv.backpacks[self.pack].take(i, k);
                        s.with(k as u8)
                    }
                    Hit::Inv(i) if Some(i) != self.locked() => {
                        let Some(s) = inv.items[i] else { return };
                        let k = if ctrl { s.count } else { 1 };
                        inv.items[i] = s.with(s.count - k);
                        s.with(k)
                    }
                    _ => None,
                };
                out.extend(s.map(Out::Throw));
            }
            SlotKey::Hotbar(j) => {
                if Some(j) == self.locked() {
                    return;
                }
                match h {
                    Hit::Pack(i) => {
                        let cell = lv.backpacks[self.pack].items[i];
                        let held = inv.items[j];
                        match (held, cell) {
                            (None, Some((s, n))) => {
                                let k = n.min(max_stack(s.id) as u32);
                                lv.backpacks[self.pack].take(i, k);
                                inv.items[j] = s.with(k as u8);
                            }
                            (Some(c), None) => {
                                if self.may_place(lv, i, &c) {
                                    let left = lv.backpacks[self.pack].put(i, c, c.count as u32);
                                    inv.items[j] = c.with(left as u8);
                                }
                            }
                            (Some(c), Some((s, n))) => {
                                if n <= max_stack(s.id) as u32 && self.may_place(lv, i, &c) && c.count as u32 <= lv.backpacks[self.pack].stack_limit(c.id) {
                                    lv.backpacks[self.pack].items[i] = Some((Stack { count: 1, ..c }, c.count as u32));
                                    inv.items[j] = s.with(n as u8);
                                }
                            }
                            (None, None) => {}
                        }
                    }
                    Hit::Inv(i) if Some(i) != self.locked() => inv.items.swap(i, j),
                    _ => {}
                }
            }
            SlotKey::Offhand => {}
        }
    }

    /// 关界面：手上拿着的放回物品栏，放不下的扔出去；记住搜索词。
    pub fn close(&mut self, lv: &mut Level, inv: &mut Inventory, out: &mut Vec<Out>) {
        if let Some(s) = inv.carried.take() {
            let left = inv.add(s, false);
            out.extend(s.with(left).map(Out::Throw));
        }
        tabs::close(self, lv, inv, out);
        // 主设置“记住搜索词”关着就清掉
        let p = &mut lv.backpacks[self.pack];
        p.search = if p.flags & super::settings::NO_KEEP_SEARCH != 0 { String::new() } else { self.search.text() };
        lv.refresh_look(self.pack);
    }

    /// Esc：在设置界面就回到背包界面（SettingsScreen.keyPressed），不关。
    pub fn back(&mut self) -> bool {
        if self.settings.take().is_some() {
            self.scroll = 0.0;
            return true;
        }
        false
    }

    pub fn frame(&mut self, inv: &Inventory, lv: &mut Level, out: &mut Vec<Out>) {
        if !self.still_there(inv, lv) {
            out.push(Out::Close);
            return;
        }
        tabs::prepare(lv, self.pack);
        // 正面展示的东西跟着格子变（ItemDisplaySettingsCategory.itemChanged）
        lv.refresh_look(self.pack);
        if self.error.as_ref().is_some_and(|e| e.0.elapsed().as_secs_f32() >= 3.0) {
            self.error = None;
        }
    }

    // ------------------------------------------------------------ 画

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &Inventory, lv: &Level) {
        self.layout(g, lv);
        if self.settings.is_some() {
            return super::settings::draw(self, g, cv, inv, lv);
        }
        let (mx, my) = g.mouse;
        let p = &lv.backpacks[self.pack];
        let (l, t) = (self.left, self.top);
        // 压暗背景
        cv.gradient(0.0, 0.0, g.size.0, g.size.1, 0xC010_1010, 0xD010_1010);
        tabs::draw_closed(self, g, cv, lv);
        self.draw_frame(g, cv, lv);
        // 升级栏（drawUpgradeBackground）
        let ups = p.upgrades.len();
        if ups > 0
            && let Some(r) = g.tex(CTL)
        {
            let hb = 6.0 + ups as f32 * 16.0;
            cv.blit_sub(r, l - 21.0, t, 26.0, 4.0, 0.0, 0.0, 26.0, 4.0, 0xFFFF_FFFF);
            cv.blit_sub(r, l - 21.0, t + 4.0, 25.0, hb - 4.0, 0.0, 4.0, 25.0, hb - 4.0, 0xFFFF_FFFF);
            cv.blit_sub(r, l - 21.0, t + hb, 25.0, 6.0, 0.0, 198.0, 25.0, 6.0, 0xFFFF_FFFF);
            let sw = self.switches(p);
            let mut prev = false;
            for k in 0..ups {
                if sw.contains(&k) {
                    let o = if prev { 1.0 } else { 0.0 };
                    let y = t + 5.0 + k as f32 * 16.0 + o;
                    cv.blit_sub(r, l - 25.0, y, 7.0, 18.0 - o, 0.0, 204.0 + o, 7.0, 18.0 - o, 0xFFFF_FFFF);
                    prev = true;
                } else {
                    prev = false;
                }
            }
        }
        // 储罐这类占列的升级画在格子右边（UpgradeInventoryControl）
        tabs::draw_columns(self, g, cv, lv);
        // 标题、物品栏字
        let title = self.title.clone();
        let tmax = (self.search_full()[0] + self.search_full()[2] - l - 10.0 - 2.0 - 8.0).max(0.0);
        let shown_title = truncate(g, &title, tmax);
        g.text(cv, &shown_title, l + 8.0, t + 6.0, LABEL, false);
        let inv_title = g.tr("container.inventory");
        g.text(cv, &inv_title, l + 8.0 + self.inv_off, t + self.inv_label_y(), LABEL, false);
        // 升级格
        let mut hover: Option<Hit> = None;
        for k in 0..ups {
            let (x, y) = self.up_pos(k);
            match p.upgrades[k] {
                Some(s) => g.item(cv, s, x, y, 0.0),
                None => {
                    if let Some(r) = g.tex("item/sophisticated/empty_upgrade_slot") {
                        cv.blit(r, x, y, 16.0, 16.0);
                    }
                }
            }
            if on_slot(mx, my, x, y) && !tabs::covers(self, lv, mx, my) {
                hover = Some(Hit::Up(k));
                cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
            }
        }
        // 背包格
        let dragging = self.drag.as_ref().filter(|d| d.1.len() > 1).cloned();
        for (v, &i) in self.cells.iter().enumerate() {
            let Some((x, y)) = self.cell_pos(v) else { continue };
            let mut cell = p.items[i];
            let mut yellow = None;
            if let (Some((b, slots)), Some(c)) = (&dragging, inv.carried)
                && slots.contains(&Hit::Pack(i))
            {
                let have = cell.map_or(0, |c| c.1);
                let per = match b {
                    0 => (c.count as usize / slots.len()) as u32,
                    1 => 1,
                    _ => c.max() as u32,
                };
                let limit = p.stack_limit(c.id);
                cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
                if have + per > limit {
                    yellow = Some(limit);
                }
                cell = Some((Stack { count: 1, ..c }, (have + per).min(limit)));
            }
            match cell {
                Some((s, n)) => self.draw_cell(g, cv, s, n, x, y, yellow),
                None => {
                    if let Some(m) = p.memorized(i) {
                        g.item(cv, Stack { count: 1, ..m }, x, y, 0.0);
                        if let Some(r) = g.tex(CTL) {
                            cv.blit_sub(r, x, y, 16.0, 16.0, 77.0, 0.0, 16.0, 16.0, 0xFFFF_FFFF);
                        }
                    }
                }
            }
            if on_slot(mx, my, x, y) && !tabs::covers(self, lv, mx, my) {
                hover = Some(Hit::Pack(i));
                cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
            }
        }
        if self.cells.is_empty() && !self.search.text().is_empty() {
            let s = g.tr("gui.sophisticatedcore.label.no_search_results");
            g.text(cv, &s, l + 7.0, t + 18.0, LABEL, false);
        }
        self.draw_bar(cv, p);
        // 玩家物品栏
        for i in 0..36 {
            let (x, y) = self.inv_pos(i);
            let mut s = inv.items[i];
            if let (Some((b, slots)), Some(c)) = (&dragging, inv.carried)
                && slots.contains(&Hit::Inv(i))
            {
                let have = s.map_or(0, |s| s.count as u32);
                let per = match b {
                    0 => (c.count as usize / slots.len()) as u32,
                    1 => 1,
                    _ => c.max() as u32,
                };
                cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
                s = c.with((have + per).min(c.max() as u32) as u8);
            }
            if let Some(s) = s {
                g.item(cv, s, x, y, 0.0);
            }
            if on_slot(mx, my, x, y) {
                hover = Some(Hit::Inv(i));
                cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
            }
        }
        // 按钮
        let ctl = g.tex(CTL);
        let icons = g.tex(ICONS);
        let small = |cv: &mut Canvas, x: f32, y: f32, fg: (f32, f32)| {
            if let Some(r) = ctl {
                let u = if over(mx, my, x, y, 12.0, 12.0) { 41.0 } else { 29.0 };
                cv.blit_sub(r, x, y, 12.0, 12.0, u, 18.0, 12.0, 12.0, 0xFFFF_FFFF);
            }
            if let Some(r) = icons {
                cv.blit_sub(r, x, y, 12.0, 12.0, fg.0, fg.1, 12.0, 12.0, 0xFFFF_FFFF);
            }
        };
        let (sx, sy) = self.sort_pos();
        small(cv, sx, sy, (0.0, 144.0));
        let by_uv = [(24.0, 144.0), (0.0, 156.0), (36.0, 144.0), (12.0, 144.0)][p.sort_by as usize % 4];
        small(cv, sx + 12.0, sy, by_uv);
        let shift = g.shift;
        let (tx, ty) = self.transfer_pos(false);
        small(cv, tx, ty, if shift { (0.0, 144.0) } else { (36.0, 156.0) });
        let (tx2, ty2) = self.transfer_pos(true);
        small(cv, tx2, ty2, if shift { (12.0, 156.0) } else { (24.0, 156.0) });
        // 升级开关
        for k in self.switches(p) {
            let (x, y) = (l - 22.0, t + 8.0 + k as f32 * 16.0);
            if let Some(r) = ctl {
                let u = if over(mx, my, x, y, 6.0, 12.0) { 71.0 } else { 65.0 };
                cv.blit_sub(r, x, y, 6.0, 12.0, u, 0.0, 6.0, 12.0, 0xFFFF_FFFF);
            }
            let on = p.upgrades[k].and_then(|s| lv.upgrade(&s)).is_none_or(|u| !u.off);
            if let Some(r) = icons {
                cv.blit_sub(r, x + 1.0, y + 1.0, 4.0, 10.0, if on { 4.0 } else { 0.0 }, 128.0, 4.0, 10.0, 0xFFFF_FFFF);
            }
        }
        // 搜索框
        let [qx, qy, qw, qh] = self.search_rect();
        cv.fill(qx, qy, qx + qw, qy + qh, 0xFF77_7777);
        if self.search.text().is_empty() && !self.focus {
            let m = "\u{1F50D}";
            let mw = g.text_width(m);
            g.text(cv, m, qx + qw / 2.0 + 2.0 - mw / 2.0, qy + 1.0, 0xFFBB_BBBB, true);
        } else {
            self.search.draw_bare(g, cv, [qx - 3.0, qy + 1.0, qw + 2.0, 8.0], self.focus, "");
        }
        // 打开着的升级页
        tabs::draw_open(self, g, cv, inv, lv);
        // 出错
        if let Some((_, _, ups_e, cells_e)) = &self.error {
            let red = (0xB02E26 & 0xFF_FFFF) | 0xAA00_0000u32;
            for &k in ups_e {
                let (x, y) = self.up_pos(k);
                cv.fill(x, y, x + 16.0, y + 16.0, red);
            }
            for (v, &i) in self.cells.iter().enumerate() {
                if cells_e.contains(&i)
                    && let Some((x, y)) = self.cell_pos(v)
                {
                    cv.fill(x, y, x + 16.0, y + 16.0, red);
                }
            }
        }
        if let Some(r) = self.pending.take() {
            let args: Vec<String> = r
                .args
                .iter()
                .map(|a| match a.as_str() {
                    "@title" => self.title.clone(),
                    a => a.strip_prefix('@').map_or_else(|| a.to_string(), |k| g.tr(k)),
                })
                .collect();
            let args: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
            let msg = g.fill(r.key, &args).replace("%d", args.first().copied().unwrap_or(""));
            if let Some(e) = self.error.as_mut() {
                e.1 = msg;
            }
        }
        if let Some((_, msg, ..)) = &self.error
            && !msg.is_empty()
        {
            let msg = msg.clone();
            let lines = g.wrap(&msg, 260.0);
            let tw = lines.iter().map(|s| g.text_width(s)).fold(0.0, f32::max);
            let th = 8.0 + if lines.len() > 1 { 2.0 + (lines.len() - 1) as f32 * 10.0 } else { 0.0 };
            let cx = (g.size.0 / 2.0).floor();
            let x0 = cx - tw / 2.0;
            let y0 = t + self.inv_label_y() + 4.0;
            let bgc = 0xF010_0010;
            let border = 0xFFB0_2E26;
            cv.fill(x0 - 3.0, y0 - 4.0, x0 + tw + 3.0, y0 - 3.0, bgc);
            cv.fill(x0 - 3.0, y0 + th + 3.0, x0 + tw + 3.0, y0 + th + 4.0, bgc);
            cv.fill(x0 - 3.0, y0 - 3.0, x0 + tw + 3.0, y0 + th + 3.0, bgc);
            cv.fill(x0 - 4.0, y0 - 3.0, x0 - 3.0, y0 + th + 3.0, bgc);
            cv.fill(x0 + tw + 3.0, y0 - 3.0, x0 + tw + 4.0, y0 + th + 3.0, bgc);
            cv.fill(x0 - 3.0, y0 - 2.0, x0 - 2.0, y0 + th + 2.0, border);
            cv.fill(x0 + tw + 2.0, y0 - 2.0, x0 + tw + 3.0, y0 + th + 2.0, border);
            cv.fill(x0 - 3.0, y0 - 3.0, x0 + tw + 3.0, y0 - 2.0, border);
            cv.fill(x0 - 3.0, y0 + th + 2.0, x0 + tw + 3.0, y0 + th + 3.0, border);
            for (k, s) in lines.iter().enumerate() {
                g.text(cv, s, x0, y0 + k as f32 * 10.0, border, false);
            }
        }
        // 手上拿着的
        if let Some(c) = inv.carried {
            let mut c = c;
            if let Some((_, slots)) = &dragging {
                let used: u32 = slots.len() as u32;
                let left = match dragging.as_ref().unwrap().0 {
                    0 => c.count as u32 - (c.count as u32 / used) * used,
                    1 => c.count as u32 - used.min(c.count as u32),
                    _ => c.max() as u32,
                };
                if left == 0 {
                    g.item(cv, Stack { count: 1, ..c }, mx - 8.0, my - 8.0, 0.0);
                    g.text(cv, "0", mx - 8.0 + 17.0 - 6.0, my - 8.0 + 9.0, 0xFFFF_FF55, true);
                    return self.tips(g, cv, inv, lv, hover);
                }
                c.count = left as u8;
            }
            g.item(cv, c, mx - 8.0, my - 8.0, 0.0);
        }
        self.tips(g, cv, inv, lv, hover);
    }

    /// 滚动条（ScrollPanel）。
    pub(super) fn draw_bar(&self, cv: &mut Canvas, p: &Pack<Stack>) {
        if !self.wide() {
            return;
        }
        let (l, t) = (self.left, self.top);
        let height = (self.shown * 18) as f32;
        let content = self.content(p);
        let extra = content - height;
        if extra > 0.0 {
            let barh = (height * height / content).floor().clamp(32.0, height);
            let bx = l + 7.0 + (self.cols * 18) as f32;
            let by = (t + 17.0 + (self.scroll * (height - barh) / extra).floor()).max(t + 17.0);
            cv.fill(bx, t + 17.0, bx + 6.0, t + 17.0 + height, 0xFF00_0000);
            cv.fill(bx, by, bx + 6.0, by + barh, 0xFF80_8080);
            cv.fill(bx, by, bx + 5.0, by + barh - 1.0, 0xFFC0_C0C0);
        }
    }

    /// 主框、格子底、格子上色（背包界面和设置界面共用）。
    pub(super) fn draw_frame(&self, g: &mut Gui, cv: &mut Canvas, lv: &Level) {
        let p = &lv.backpacks[self.pack];
        let (l, t, w, h) = (self.left, self.top, self.w, self.h);
        // 主框（StorageGuiHelper.renderStorageBackground）
        if let Some(r) = g.tex(self.bg) {
            let slots_h = h - 114.0;
            let half = (slots_h / 2.0).floor().min(150.0);
            let mut yo = 0.0;
            cv.blit_sub(r, l, t, w, 17.0 + half, 0.0, 0.0, w, 17.0 + half, 0xFFFF_FFFF);
            if slots_h / 2.0 > 150.0 {
                let mid = ((slots_h / 2.0).floor() - 150.0) * 2.0;
                cv.blit_sub(r, l, t + 17.0 + half, w, mid, 0.0, 17.0, w, mid, 0xFFFF_FFFF);
                yo = mid;
            }
            let ph = 97.0 + half;
            cv.blit_sub(r, l, t + yo + 17.0 + half, w, ph, 0.0, 256.0 - ph, w, ph, 0xFFFF_FFFF);
        }
        // 格子底（renderSlotsBackground）
        let visible = if self.wide() {
            let first = (self.scroll / 18.0) as usize * self.cols;
            self.cells.len().saturating_sub(first).min(self.shown * self.cols)
        } else {
            self.cells.len()
        };
        if let Some(r) = g.tex(SLOTS) {
            let full = visible / self.cols.max(1);
            let rest = visible % self.cols.max(1);
            let mut y = t + 17.0;
            let mut left_rows = full;
            while left_rows > 0 {
                let k = left_rows.min(12);
                let hh = (k * 18) as f32;
                let ww = (self.cols * 18) as f32;
                cv.blit_sub(r, l + 7.0, y, ww, hh, 0.0, 0.0, ww, hh, 0xFFFF_FFFF);
                y += 216.0;
                left_rows -= k;
            }
            if rest > 0 {
                let ww = (rest * 18) as f32;
                cv.blit_sub(r, l + 7.0, t + 17.0 + (full * 18) as f32, ww, 18.0, 0.0, 0.0, ww, 18.0, 0xFFFF_FFFF);
            }
        }
        // 不整理的格子等上色（getSlotOverlayColors）
        for (v, &i) in self.cells.iter().enumerate() {
            if let Some((x, y)) = self.cell_pos(v) {
                let colors = super::settings::overlay(p, i);
                if !colors.is_empty() {
                    let stripe = (16 / colors.len()) as f32;
                    for (k, c) in colors.iter().enumerate() {
                        let y0 = y + k as f32 * stripe;
                        let y1 = if k == colors.len() - 1 { y + 16.0 } else { y0 + stripe };
                        cv.fill(x, y0, x + 16.0, y1, (c & 0xFF_FFFF) | 0x5000_0000);
                    }
                }
            }
        }
    }

    /// 一格背包里的东西：超过 99 的数量缩写、缩小（renderStackCount）。
    pub(super) fn draw_cell(&self, g: &mut Gui, cv: &mut Canvas, s: Stack, n: u32, x: f32, y: f32, yellow: Option<u32>) {
        if n <= 99 && yellow.is_none() {
            return g.item(cv, Stack { count: n.max(1) as u8, ..s }, x, y, 0.0);
        }
        g.item(cv, Stack { count: 1, ..s }, x, y, 0.0);
        let text = abbreviate(yellow.unwrap_or(n));
        let color = if yellow.is_some() { 0xFFFF_FF55 } else { 0xFFFF_FFFF };
        let tw = g.text_width(&text);
        let k = (16.0 / tw).min(1.0);
        let old = cv.scale;
        cv.scale = old * k;
        let tx = (x + 19.0 - 2.0 - tw * k) / k;
        let ty = (y + 6.0 + 3.0 + (1.0 / (k * k) - 1.0)) / k;
        g.text(cv, &text, tx, ty, color, true);
        cv.scale = old;
    }

    fn tips(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &Inventory, lv: &Level, hover: Option<Hit>) {
        let (mx, my) = g.mouse;
        if tabs::tips(self, g, cv, inv, lv) {
            return;
        }
        let p = &lv.backpacks[self.pack];
        if inv.carried.is_none() {
            let lines = match hover {
                Some(Hit::Pack(i)) => p.items[i].map(|(s, n)| {
                    let mut l = super::lines(g, lv, &s);
                    let limit = p.stack_limit(s.id);
                    if limit != max_stack(s.id) as u32 {
                        let a = format!("{} / {}", abbreviate_full(n), abbreviate_full(limit));
                        l.push((g.fill("gui.sophisticatedcore.tooltip.stack_count", &[&a]), 0xFFAA_AAAA));
                    }
                    l
                }),
                Some(Hit::Inv(i)) => inv.items[i].map(|s| super::lines(g, lv, &s)),
                Some(Hit::Up(k)) => p.upgrades[k].map(|s| super::lines(g, lv, &s)),
                _ => None,
            };
            if let Some(l) = lines {
                return tooltip(g, cv, &l, mx, my, true);
            }
        }
        // 按钮的说明
        let (sx, sy) = self.sort_pos();
        let key = |k: &str| format!("gui.sophisticatedcore.buttons.{k}");
        let mut lines: Vec<(String, u32)> = Vec::new();
        if over(mx, my, sx, sy, 12.0, 12.0) {
            lines.push((g.tr(&key("sort_action")), 0xFFFF_FFFF));
        } else if over(mx, my, sx + 12.0, sy, 12.0, 12.0) {
            let k = ["sort_by_name", "sort_by_mod", "sort_by_count", "sort_by_tags"][p.sort_by as usize % 4];
            lines.push((g.tr(&key(k)), 0xFFFF_FFFF));
        } else {
            for to_inv in [false, true] {
                let (x, y) = self.transfer_pos(to_inv);
                if over(mx, my, x, y, 12.0, 12.0) {
                    let base = if to_inv { "transfer_to_inventory" } else { "transfer_to_storage" };
                    if g.shift {
                        lines.push((g.tr(&key(base)), 0xFFFF_FFFF));
                    } else {
                        lines.push((g.tr(&key(&format!("{base}_filtered"))), 0xFFFF_FFFF));
                        lines.push((g.tr(&key(&format!("{base}_filtered.transfer_all"))), 0xFF55_5555));
                    }
                }
            }
            for k in self.switches(p) {
                if over(mx, my, self.left - 22.0, self.top + 8.0 + k as f32 * 16.0, 6.0, 12.0) {
                    let on = p.upgrades[k].and_then(|s| lv.upgrade(&s)).is_none_or(|u| !u.off);
                    let (k2, c) = if on { ("upgrade_switch_enabled", 0xFF55_FF55) } else { ("upgrade_switch_disabled", 0xFFFF_5555) };
                    lines.push((g.tr(&key(k2)), c));
                }
            }
            let [qx, qy, qw, qh] = self.search_rect();
            if !self.focus && over(mx, my, qx, qy, qw, qh) {
                lines.push((g.tr("gui.sophisticatedcore.text_box.search_box"), 0xFFFF_FFFF));
                lines.push((g.tr("gui.sophisticatedcore.text_box.search_box_detail"), 0xFFAA_AAAA));
            }
            // 标题被截断时
            let full = self.title.clone();
            let tmax = (self.search_full()[0] + self.search_full()[2] - self.left - 10.0 - 2.0 - 8.0).max(0.0);
            if !self.focus && g.text_width(&full) > tmax && over(mx, my, self.left + 8.0, self.top + 6.0, tmax, 9.0) {
                lines.push((full, 0xFFFF_FFFF));
            }
        }
        tooltip(g, cv, &lines, mx, my, false);
    }
}

/// 数量写全（千分位），提示里用（NumberFormat）。
pub(super) fn abbreviate_full(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 字太长截断加省略号（Label.getTruncatedText）。
pub(super) fn truncate(g: &mut Gui, s: &str, max: f32) -> String {
    if max <= 0.0 || g.text_width(s) <= max {
        return s.to_string();
    }
    let ell = "...";
    let ew = g.text_width(ell);
    let mut out = String::new();
    for c in s.chars() {
        let mut t = out.clone();
        t.push(c);
        if g.text_width(&t) + ew > max {
            break;
        }
        out = t;
    }
    out + ell
}
