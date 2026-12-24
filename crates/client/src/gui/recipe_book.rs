//! 配方书（原版 RecipeBookComponent / RecipeBookPage / OverlayRecipeComponent）。
//! 所有配方一开始就都能看到（没有“解锁”）。摆原料在 screen.rs 的 place_recipe。

use std::collections::HashMap;
use std::time::Instant;

use super::Gui;
use super::canvas::Canvas;
use super::menu::edit::Edit;
use super::screen::{SlotRef, tooltip};
use crate::inventory::{Slot, Stack};
use sim::rules::{Ids, Recipe, rules};
use world::BlockId;
use world::blocks::reg;

const WHITE: u32 = 0xFFFF_FFFF;
const W: f32 = 147.0;
const H: f32 = 166.0;

type Tab = (&'static str, &'static [&'static str]);

/// 每种界面的页签：(分类, 图标)；分类空着 = 搜索页。
const TABS: [&[Tab]; 4] = [
    &[("", &[]), ("equipment", &["iron_axe", "golden_sword"]), ("building", &["bricks"]), ("misc", &["lava_bucket", "apple"]), ("redstone", &["redstone"])],
    &[("", &[]), ("food", &["baked_potato"]), ("blocks", &["stone"]), ("misc", &["lava_bucket", "emerald"])],
    &[("", &[]), ("blocks", &["redstone_ore"]), ("misc", &["iron_shovel", "golden_leggings"])],
    &[("", &[]), ("food", &["baked_potato"])],
];

struct Group {
    page: &'static str,
    list: Vec<usize>,
}

struct Overlay {
    /// (配方, 现在能不能做)
    list: Vec<(usize, bool)>,
    x: f32,
    y: f32,
}

impl Overlay {
    fn cols(&self) -> usize {
        if self.list.len() <= 16 { 4 } else { 5 }
    }
    fn button(&self, i: usize) -> [f32; 4] {
        let c = self.cols();
        [self.x + 4.0 + 25.0 * (i % c) as f32, self.y + 5.0 + 25.0 * (i / c) as f32, 24.0, 24.0]
    }
}

pub struct Ghost {
    pub slot: SlotRef,
    pub items: Vec<Stack>,
}

pub enum Reply {
    Ignored,
    Used,
    /// 按钮：要响一声。
    Clicked,
    /// 摆这条配方；true = 尽量多摆。
    Place(usize, bool),
}

pub struct Book {
    /// 0 合成 1 熔炉 2 高炉 3 烟熏炉
    pub kind: usize,
    pub open: bool,
    pub filter: bool,
    pub search: Edit,
    pub focused: bool,
    pub ghost: Vec<Ghost>,
    /// 按住 Ctrl 时图标不轮换。
    pub hold: bool,
    tab: usize,
    page: usize,
    time: f32,
    last: Instant,
    groups: Vec<Group>,
    craftable: Vec<bool>,
    /// 这一页签里的（groups 的下标）。
    shown: Vec<usize>,
    shown_for: Option<(usize, bool, String)>,
    stamp: Option<Vec<Slot>>,
    overlay: Option<Overlay>,
    placed: Option<usize>,
    pub again: Option<usize>,
}

fn over(m: (f32, f32), [x, y, w, h]: [f32; 4]) -> bool {
    m.0 >= x && m.1 >= y && m.0 < x + w && m.1 < y + h
}

/// 能当原料的：没用过、没起名、没装东西的（StackedContents.accountSimpleStack）。
pub fn plain(s: &Stack) -> bool {
    s.damage == 0 && s.tag == 0 && s.title == 0
}

/// 每种原料都拿 n 个，够不够；够的话返回每格用哪种（空格子是 None）。
pub fn assign(key: &[Ids], have: &HashMap<BlockId, u32>, n: u32) -> Option<Vec<Option<BlockId>>> {
    fn find(i: usize, key: &[Ids], cap: &HashMap<BlockId, u32>, used: &mut HashMap<BlockId, Vec<usize>>, seen: &mut Vec<BlockId>) -> bool {
        for &id in key[i].iter() {
            let c = cap.get(&id).copied().unwrap_or(0) as usize;
            if c == 0 || seen.contains(&id) {
                continue;
            }
            seen.push(id);
            if used.entry(id).or_default().len() < c {
                used.get_mut(&id).unwrap().push(i);
                return true;
            }
            for k in 0..c {
                let other = used[&id][k];
                if find(other, key, cap, used, seen) {
                    used.get_mut(&id).unwrap()[k] = i;
                    return true;
                }
            }
        }
        false
    }
    let cap: HashMap<BlockId, u32> = have.iter().map(|(&k, &v)| (k, v / n.max(1))).collect();
    let mut used = HashMap::new();
    for i in (0..key.len()).filter(|&i| !key[i].is_empty()) {
        if !find(i, key, &cap, &mut used, &mut Vec::new()) {
            return None;
        }
    }
    let mut out = vec![None; key.len()];
    for (id, l) in used {
        l.into_iter().for_each(|i| out[i] = Some(id));
    }
    Some(out)
}

/// 最多能摆几份（到 64）。
pub fn biggest(key: &[Ids], have: &HashMap<BlockId, u32>) -> u32 {
    let (mut lo, mut hi) = (0, 64);
    while lo < hi {
        let m = (lo + hi + 1) / 2;
        if assign(key, have, m).is_some() { lo = m } else { hi = m - 1 }
    }
    lo
}

/// 配方在 gw × gh 的格子里怎么摆：(格子, 第几个原料)。照 PlaceRecipeHelper。
pub fn spots(r: &Recipe, gw: usize, gh: usize) -> Vec<(usize, usize)> {
    let (rw, rh) = if r.w > 0 { (r.w, r.h) } else { (gw, gh) };
    let start = |g: usize, r: usize| if (r as f32) < g as f32 / 2.0 { ((g - r) as f32 / 2.0).floor() as usize } else { 0 };
    let (x0, y0) = (start(gw, rw), start(gh, rh));
    (0..r.key.len()).filter(|&i| !r.key[i].is_empty()).map(|i| ((y0 + i / rw) * gw + x0 + i % rw, i)).collect()
}

impl Book {
    pub fn new(kind: usize, grid: usize, [open, filter]: [bool; 2]) -> Self {
        let mut groups: Vec<Group> = Vec::new();
        let mut at: HashMap<(&str, &str), usize> = HashMap::new();
        let name = ["", "furnace", "blast_furnace", "smoker"][kind];
        for (i, r) in rules().book.iter().enumerate() {
            let fits = match (kind, r.cook) {
                (0, 0) => if r.w > 0 { r.w <= grid && r.h <= grid } else { r.key.len() <= grid * grid },
                (1.., 1..) if r.station.is_some() => r.station == Some(name),
                (1.., 1..) => r.key[0].first().is_some_and(|&id| rules().smelt_in(name, id).is_some()),
                _ => false,
            };
            if !fits {
                continue;
            }
            if r.group.is_empty() {
                groups.push(Group { page: &r.page, list: vec![i] });
            } else {
                let k = *at.entry((&r.page, &r.group)).or_insert_with(|| {
                    groups.push(Group { page: &r.page, list: vec![] });
                    groups.len() - 1
                });
                groups[k].list.push(i);
            }
        }
        Self {
            kind,
            open,
            filter,
            search: Edit::new("", 50),
            focused: false,
            ghost: Vec::new(),
            hold: false,
            tab: 0,
            page: 0,
            time: 0.0,
            last: Instant::now(),
            groups,
            craftable: Vec::new(),
            shown: Vec::new(),
            shown_for: None,
            stamp: None,
            overlay: None,
            placed: None,
            again: None,
        }
    }

    pub fn set_open(&mut self, on: bool) {
        self.open = on;
        self.overlay = None;
        self.focused = false;
        self.stamp = None;
    }

    /// 点了合成格：不再显示虚影。
    pub fn forget(&mut self) {
        self.placed = None;
        self.ghost.clear();
    }

    /// 屏幕窄于 379 时盖在界面上面。
    pub fn narrow(gui: (f32, f32)) -> bool {
        gui.0 < 379.0
    }

    pub fn origin(gui: (f32, f32)) -> (f32, f32) {
        let x = ((gui.0 - W) / 2.0).floor() - if Self::narrow(gui) { 0.0 } else { 86.0 };
        (x, ((gui.1 - H) / 2.0).floor())
    }

    pub fn update(&mut self, gui: &Gui, items: &[Slot], input: &[Slot]) {
        if !self.open {
            return;
        }
        let same = self.stamp.as_ref().is_some_and(|s| s.len() == items.len() + input.len() && s.iter().eq(items.iter().chain(input)));
        if !same {
            self.stamp = Some(items.iter().chain(input).copied().collect());
            let have = stock(items.iter().chain(input));
            let book = &rules().book;
            self.craftable = vec![false; book.len()];
            for &i in self.groups.iter().flat_map(|g| &g.list) {
                self.craftable[i] = assign(&book[i].key, &have, 1).is_some();
            }
        }
        let want = (self.tab, self.filter, self.search.text().to_lowercase());
        if same && self.shown_for.as_ref() == Some(&want) {
            return;
        }
        let (page, q) = (TABS[self.kind][self.tab].0, want.2.as_str());
        let hit = |i: &usize| {
            let id = rules().book[*i].out.id;
            gui.item_name(id).to_lowercase().contains(q) || sim::item::name(id).contains(q)
        };
        self.shown = (0..self.groups.len())
            .filter(|&k| {
                let g = &self.groups[k];
                (page.is_empty() || g.page == page) && (q.is_empty() || g.list.iter().any(hit)) && (!self.filter || g.list.iter().any(|&i| self.craftable[i]))
            })
            .collect();
        if self.page >= self.pages() || self.shown_for.as_ref().is_some_and(|w| w.0 != want.0) {
            self.page = 0;
        }
        self.shown_for = Some(want);
    }

    fn pages(&self) -> usize {
        self.shown.len().div_ceil(20)
    }

    fn turn(&self) -> usize {
        (self.time / 30.0) as usize
    }

    /// 一组里现在显示哪几条。
    fn entries(&self, g: usize) -> Vec<usize> {
        self.groups[g].list.iter().copied().filter(|&i| !self.filter || self.craftable[i]).collect()
    }

    fn tab_rect(&self, gui: (f32, f32), i: usize) -> [f32; 4] {
        let (x, y) = Self::origin(gui);
        [x - 30.0, y + 3.0 + 27.0 * i as f32, 35.0, 27.0]
    }

    fn on_page(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.shown.iter().copied().skip(self.page * 20).take(20).enumerate()
    }

    /// 鼠标下面的那一格：(第几格, 哪一组)。
    fn slot_at(&self, gui: (f32, f32), m: (f32, f32)) -> Option<(usize, usize)> {
        let (x, y) = Self::origin(gui);
        self.on_page().find(|&(i, _)| over(m, [x + 11.0 + 25.0 * (i % 5) as f32, y + 31.0 + 25.0 * (i / 5) as f32, 25.0, 25.0]))
    }

    /// 点在配方书或者它的页签上（不算点在界面外面）。
    pub fn covers(&self, gui: (f32, f32), m: (f32, f32)) -> bool {
        let (x, y) = Self::origin(gui);
        self.open && (over(m, [x, y, W + 2.0, H]) || over(m, self.tab_rect(gui, self.tab)))
    }

    /// 输入框的位置（输入法候选框用）。
    pub fn field(gui: (f32, f32)) -> [f32; 4] {
        let (x, y) = Self::origin(gui);
        [x + 25.0, y + 13.0, 81.0, 14.0]
    }

    pub fn click(&mut self, gui: &mut Gui, m: (f32, f32), button: u8, shift: bool) -> Reply {
        if !self.open {
            return Reply::Ignored;
        }
        let (x, y) = Self::origin(gui.size);
        if let Some(o) = self.overlay.take() {
            if button == 0
                && let Some(i) = (0..o.list.len()).find(|&i| over(m, o.button(i)))
            {
                let r = o.list[i].0;
                self.overlay = Some(o);
                return self.choose(r, shift);
            }
            return Reply::Used;
        }
        if button == 0 && self.page + 1 < self.pages() && over(m, [x + 93.0, y + 137.0, 12.0, 17.0]) {
            self.page += 1;
            return Reply::Clicked;
        }
        if button == 0 && self.page > 0 && over(m, [x + 38.0, y + 137.0, 12.0, 17.0]) {
            self.page -= 1;
            return Reply::Clicked;
        }
        if button < 2
            && let Some((i, g)) = self.slot_at(gui.size, m)
        {
            let e = self.entries(g);
            if button == 0 {
                return self.choose(e[self.turn() % e.len()], shift);
            }
            if e.len() > 1 {
                let b = (x + 11.0 + 25.0 * (i % 5) as f32, y + 31.0 + 25.0 * (i / 5) as f32);
                self.show_overlay(g, b, (x + (W / 2.0).floor(), y + 13.0 + H / 2.0));
            }
            return Reply::Clicked;
        }
        if button != 0 {
            return Reply::Ignored;
        }
        let f = Self::field(gui.size);
        if over(m, [x + 8.0, f[1], 25.0 + f[2] - 8.0, f[3]]) {
            self.focused = true;
            self.search.focus();
            self.search.click(gui, m.0 - f[0] - 4.0, shift);
            return Reply::Used;
        }
        self.focused = false;
        if over(m, [x + 110.0, y + 12.0, 26.0, 16.0]) {
            self.filter = !self.filter;
            return Reply::Clicked;
        }
        if let Some(i) = (0..TABS[self.kind].len()).find(|&i| i != self.tab && over(m, self.tab_rect(gui.size, i))) {
            self.tab = i;
            return Reply::Clicked;
        }
        Reply::Ignored
    }

    /// 点了一条配方。做不了的连点两次不再理会。
    pub fn choose(&mut self, r: usize, shift: bool) -> Reply {
        if !self.craftable[r] && self.placed == Some(r) {
            return Reply::Used;
        }
        self.placed = Some(r);
        self.again = Some(r);
        self.ghost.clear();
        Reply::Place(r, shift)
    }

    /// 右键：把这一组摊开（位置算法照 OverlayRecipeComponent.init）。
    fn show_overlay(&mut self, g: usize, (bx, by): (f32, f32), (cx, cy): (f32, f32)) {
        let l = &self.groups[g].list;
        let mut list: Vec<(usize, bool)> = l.iter().filter(|&&i| self.craftable[i]).map(|&i| (i, true)).collect();
        if !self.filter {
            list.extend(l.iter().filter(|&&i| !self.craftable[i]).map(|&i| (i, false)));
        }
        let n = list.len();
        let cols = if n <= 16 { 4 } else { 5 };
        let (mut x, mut y) = (bx, by);
        let right = x + n.min(cols) as f32 * 25.0 - (cx + 50.0);
        if right > 0.0 {
            x -= 25.0 * (right / 25.0).floor();
        }
        let bottom = y + n.div_ceil(cols) as f32 * 25.0 - (cy + 50.0);
        if bottom > 0.0 {
            y -= 25.0 * (bottom / 25.0).ceil();
        }
        if y < cy - 100.0 {
            y -= 25.0 * ((y - (cy - 100.0)) / 25.0).ceil();
        }
        self.overlay = Some(Overlay { list, x, y });
    }

    fn icon(gui: &mut Gui, cv: &mut Canvas, id: BlockId, x: f32, y: f32, size: f32) {
        let r = gui.icons.item(id, gui.scale, &mut gui.atlas);
        cv.blit(r, x, y, size, size);
    }

    pub fn draw(&mut self, gui: &mut Gui, cv: &mut Canvas) {
        let dt = self.last.elapsed().as_secs_f32().min(1.0);
        self.last = Instant::now();
        if !self.hold {
            self.time += dt * 20.0;
        }
        if !self.open {
            return;
        }
        let m = gui.mouse;
        let (x, y) = Self::origin(gui.size);
        if let Some(r) = gui.tex("gui/recipe_book") {
            cv.blit_sub(r, x, y, W, H, 1.0, 1.0, W, H, WHITE);
        }
        let hint = gui.tr("gui.recipebook.search_hint");
        let focused = self.focused;
        self.search.draw(gui, cv, Self::field(gui.size), focused, &hint);
        for (i, (_, icons)) in TABS[self.kind].iter().enumerate() {
            let [tx, ty, w, h] = self.tab_rect(gui.size, i);
            let on = i == self.tab;
            let tx = if on { tx - 2.0 } else { tx };
            if let Some(r) = gui.sprite(if on { "recipe_book/tab_selected" } else { "recipe_book/tab" }) {
                cv.blit(r, tx, ty, w, h);
            }
            if icons.is_empty() && let Some(r) = gui.tex("item/compass_16") {
                cv.blit(r, tx + 9.0, ty + 5.0, 16.0, 16.0);
            }
            for (k, n) in icons.iter().enumerate() {
                if let Some(id) = reg().item(n) {
                    let off = if icons.len() > 1 { [3.0, 14.0][k] } else { 9.0 };
                    Self::icon(gui, cv, id, tx + off, ty + 5.0, 16.0);
                }
            }
        }
        let fr = [x + 110.0, y + 12.0, 26.0, 16.0];
        let n = format!("recipe_book/{}filter_{}{}", if self.kind > 0 { "furnace_" } else { "" }, if self.filter { "enabled" } else { "disabled" }, if over(m, fr) { "_highlighted" } else { "" });
        if let Some(r) = gui.sprite(&n) {
            cv.blit(r, fr[0], fr[1], fr[2], fr[3]);
        }
        let pages = self.pages();
        if pages > 1 {
            let t = gui.tr("gui.recipebook.page").replacen("%s", &(self.page + 1).to_string(), 1).replacen("%s", &pages.to_string(), 1);
            let w = gui.text_width(&t);
            gui.text(cv, &t, x - (w / 2.0).floor() + 73.0, y + 141.0, WHITE, true);
        }
        let list: Vec<(usize, usize)> = self.on_page().collect();
        for (i, g) in list {
            let e = self.entries(g);
            if e.is_empty() {
                continue;
            }
            let (bx, by) = (x + 11.0 + 25.0 * (i % 5) as f32, y + 31.0 + 25.0 * (i / 5) as f32);
            let many = e.len() > 1;
            let can = self.groups[g].list.iter().any(|&i| self.craftable[i]);
            let n = format!("recipe_book/slot_{}{}", if many { "many_" } else { "" }, if can { "craftable" } else { "uncraftable" });
            if let Some(r) = gui.sprite(&n) {
                cv.blit(r, bx, by, 25.0, 25.0);
            }
            let out = |i: usize| rules().book[i].out;
            let s = out(e[self.turn() % e.len()]);
            let mut off = 4.0;
            if many && e.iter().all(|&i| out(i).id == s.id) {
                Self::icon(gui, cv, s.id, bx + 5.0, by + 5.0, 16.0);
                off = 3.0;
            }
            Self::icon(gui, cv, s.id, bx + off, by + off, 16.0);
        }
        for (dir, ax, show) in [("forward", 93.0, self.page + 1 < pages), ("backward", 38.0, self.page > 0)] {
            let r = [x + ax, y + 137.0, 12.0, 17.0];
            if show && let Some(s) = gui.sprite(&format!("recipe_book/page_{dir}{}", if over(m, r) { "_highlighted" } else { "" })) {
                cv.blit(s, r[0], r[1], r[2], r[3]);
            }
        }
        if let Some(o) = &self.overlay {
            let cols = o.cols();
            let (w, h) = (o.list.len().min(cols) as f32 * 25.0 + 8.0, o.list.len().div_ceil(cols) as f32 * 25.0 + 8.0);
            if let Some(r) = gui.sprite("recipe_book/overlay_recipe") {
                cv.nine_slice(r, o.x, o.y, w, h, [4.0; 4], WHITE, false);
            }
            for (i, &(r, can)) in o.list.iter().enumerate() {
                let b = o.button(i);
                let n = format!(
                    "recipe_book/{}_overlay{}{}",
                    if self.kind > 0 { "furnace" } else { "crafting" },
                    if can { "" } else { "_disabled" },
                    if over(m, b) { "_highlighted" } else { "" }
                );
                if let Some(s) = gui.sprite(&n) {
                    cv.blit(s, b[0], b[1], b[2], b[3]);
                }
                let r = &rules().book[r];
                let at = if self.kind > 0 { vec![(4, 0)] } else { spots(r, 3, 3) };
                for (cell, k) in at {
                    let ids = &r.key[k];
                    let (cx, cy) = (b[0] + 5.0 + (cell % 3) as f32 * 7.0, b[1] + 5.0 + (cell / 3) as f32 * 7.0);
                    Self::icon(gui, cv, ids[self.turn() % ids.len()], cx - 3.0, cy - 3.0, 6.0);
                }
            }
        }
    }

    pub fn ghost_item(&self, g: &Ghost) -> Stack {
        g.items[self.turn() % g.items.len()]
    }

    pub fn tooltip(&self, gui: &mut Gui, cv: &mut Canvas) {
        if !self.open {
            return;
        }
        let m = gui.mouse;
        let (x, y) = Self::origin(gui.size);
        if self.overlay.is_none()
            && let Some((_, g)) = self.slot_at(gui.size, m)
        {
            let e = self.entries(g);
            if e.is_empty() {
                return;
            }
            let mut lines = vec![(gui.item_name(rules().book[e[self.turn() % e.len()]].out.id), WHITE)];
            if e.len() > 1 {
                lines.push((gui.tr("gui.recipebook.moreRecipes"), WHITE));
            }
            tooltip(gui, cv, &lines, m.0, m.1, true);
            return;
        }
        let key = if over(m, [x + 110.0, y + 12.0, 26.0, 16.0]) {
            if self.filter {
                ["gui.recipebook.toggleRecipes.craftable", "gui.recipebook.toggleRecipes.smeltable", "gui.recipebook.toggleRecipes.blastable", "gui.recipebook.toggleRecipes.smokable"][self.kind]
            } else {
                "gui.recipebook.toggleRecipes.all"
            }
        } else if self.page + 1 < self.pages() && over(m, [x + 93.0, y + 137.0, 12.0, 17.0]) {
            "gui.recipebook.next_page"
        } else if self.page > 0 && over(m, [x + 38.0, y + 137.0, 12.0, 17.0]) {
            "gui.recipebook.previous_page"
        } else {
            return;
        };
        let t = gui.tr(key);
        tooltip(gui, cv, &[(t, WHITE)], m.0, m.1, false);
    }
}

/// 一共有多少能用的原料。
pub fn stock<'a>(slots: impl Iterator<Item = &'a Slot>) -> HashMap<BlockId, u32> {
    let mut have = HashMap::new();
    for s in slots.flatten().filter(|s| plain(s)) {
        *have.entry(s.id).or_insert(0) += s.count as u32;
    }
    have
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        let id = |n: &str| reg().item(n).unwrap();
        let find = |n: &str, w: usize| rules().book.iter().find(|r| r.out.id == id(n) && r.w == w && r.cook == 0).unwrap();
        // 火把：一根木棍 + 一块煤，竖着一列，3×3 里放中间
        let torch = find("torch", 1);
        assert_eq!(spots(torch, 3, 3), vec![(1, 0), (4, 1)]);
        assert_eq!(spots(torch, 2, 2), vec![(0, 0), (2, 1)]);
        let have = HashMap::from([(id("stick"), 5), (id("coal"), 2), (id("charcoal"), 3)]);
        // 一份里每格只能用一种：最多 3 份（木炭）
        assert_eq!(biggest(&torch.key, &have), 3);
        // 工作台：四格可以各用各的木板
        let table = find("crafting_table", 2);
        let have = HashMap::from([(id("oak_planks"), 1), (id("birch_planks"), 3)]);
        assert_eq!(biggest(&table.key, &have), 1);
        assert_eq!(biggest(&table.key, &HashMap::from([(id("oak_planks"), 3)])), 0);
    }
}
