//! 配方窗口（JEI 的 RecipesGui）：上面是分类页签，中间一页几条配方，左边是用什么方块做，每条右边有 + 和书签。

use std::collections::HashMap;
use std::time::Duration;

use super::recipes::{Part, Place, Role, table};
use super::{BAR, GRAY, Hit, Look, R, RED, WHITE, center, item, nine, sprite};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::recipe_book::{assign, stock};
use crate::gui::screen::Station;
use crate::inventory::{Slot as Cell, Stack};
use crate::options::format;
use world::BlockId;

const TAB: f32 = 24.0;
/// 配方底框比内容大一圈。
const EDGE: f32 = 4.0;
const DIM: u32 = 0xFF80_8080;

/// “+” 能不能用。
#[derive(Clone, PartialEq)]
enum Can {
    Yes,
    /// 缺哪几格（Entry::slots 的下标）。
    Missing(Vec<usize>),
    TooLarge,
}

struct Shown {
    entry: usize,
    /// 内容左上角。
    at: (f32, f32),
    put: Option<(R, Can)>,
    mark: Option<R>,
}

pub struct View {
    /// 查的是什么；None = 全部配方。
    focus: Option<(BlockId, Role)>,
    /// (哪一类, 这一类里的哪几条)。
    cats: Vec<(usize, Vec<usize>)>,
    sel: usize,
    first: usize,
    /// 这一类排好序的；None = 要重排。
    order: Option<Vec<usize>>,
    stamp: Vec<Cell>,
    have: HashMap<BlockId, u32>,
    tab_page: Option<usize>,
    // 下面是排版算出来的
    pub area: R,
    per: usize,
    w: f32,
    shown: Vec<Shown>,
    nav: [R; 4],
    tabs: Vec<(R, usize)>,
    tab_nav: R,
    per_tabs: usize,
    stations: R,
    options: R,
}

impl View {
    fn new(focus: Option<(BlockId, Role)>, cats: Vec<(usize, Vec<usize>)>) -> Option<Self> {
        (!cats.is_empty()).then(|| Self {
            focus,
            cats,
            sel: 0,
            first: 0,
            order: None,
            stamp: Vec::new(),
            have: HashMap::new(),
            tab_page: None,
            area: R::default(),
            per: 1,
            w: 0.0,
            shown: Vec::new(),
            nav: [R::default(); 4],
            tabs: Vec::new(),
            tab_nav: R::default(),
            per_tabs: 1,
            stations: R::default(),
            options: R::default(),
        })
    }

    /// 做它的 / 用到它的。用途里先列它自己当工作方块的那几类（整类）。
    pub fn of(id: BlockId, role: Role) -> Option<Self> {
        let t = table();
        let station = |c: usize| role == Role::In && t[c].stations.iter().any(|s| s.id == id);
        let whole = (0..t.len()).filter(|&c| station(c)).map(|c| (c, (0..t[c].list.len()).collect::<Vec<_>>()));
        let some = (0..t.len()).filter(|&c| !station(c)).map(|c| (c, (0..t[c].list.len()).filter(|&e| t[c].list[e].has(id, role)).collect::<Vec<_>>()));
        Self::new(Some((id, role)), whole.chain(some).filter(|c| !c.1.is_empty()).collect())
    }

    /// 这几类的全部配方。
    pub fn all(uids: &[&str]) -> Option<Self> {
        let t = table();
        Self::new(None, uids.iter().filter_map(|u| t.iter().position(|c| c.uid == *u)).map(|c| (c, (0..t[c].list.len()).collect())).collect())
    }

    /// 所有类的全部配方，停在现在这一类。
    pub fn everything(&self) -> Option<Self> {
        self.focus?;
        let mut v = Self::all(&table().iter().map(|c| c.uid).collect::<Vec<_>>())?;
        v.sel = self.cats[self.sel].0;
        Some(v)
    }

    /// 翻到第 c 类的第 e 条：排到最前面。
    pub fn go(&mut self, c: usize, e: usize) {
        if let Some(i) = self.cats.iter().position(|x| x.0 == c) {
            self.sel = i;
            let l = &mut self.cats[i].1;
            if let Some(k) = l.iter().position(|&x| x == e) {
                l[..=k].rotate_right(1);
            }
            self.order = None;
        }
    }

    pub fn resort(&mut self) {
        self.order = None;
    }

    fn pages(&self) -> usize {
        self.cats[self.sel].1.len().div_ceil(self.per).max(1)
    }

    fn select(&mut self, i: usize) {
        (self.sel, self.first, self.order, self.tab_page) = (i, 0, None, None);
    }

    /// 翻页、换类。返回有没有动。
    pub fn act(&mut self, h: Hit) -> bool {
        let wrap = |v: usize, d: i32, n: usize| (v as i32 + d).rem_euclid(n.max(1) as i32) as usize;
        match h {
            Hit::Category(d) if self.cats.len() > 1 => self.select(wrap(self.sel, d, self.cats.len())),
            Hit::Tab(i) if i != self.sel => self.select(i),
            Hit::RecipePage(d) if self.pages() > 1 => self.first = wrap(self.first / self.per, d, self.pages()) * self.per,
            Hit::TabPage(d) => self.tab_page = Some(wrap(self.tab_page.unwrap_or(0), d, self.cats.len().div_ceil(self.per_tabs))),
            _ => return false,
        }
        true
    }

    pub fn wheel(&mut self, m: (f32, f32), dir: i32) {
        if self.tabs.iter().any(|t| t.0.has(m)) { self.act(Hit::TabPage(dir)) } else { self.act(Hit::RecipePage(dir)) };
    }

    /// 第 i 条是哪个。
    pub fn entry(&self, i: usize) -> Option<(usize, usize)> {
        Some((self.cats[self.sel].0, self.shown.get(i)?.entry))
    }

    pub fn place(&self, i: usize) -> Option<Place> {
        let s = self.shown.get(i)?;
        matches!(s.put, Some((_, Can::Yes))).then(|| table()[self.cats[self.sel].0].list[s.entry].place).flatten()
    }

    /// 窗口连同左边挂着的东西最左到哪。
    pub fn left(&self) -> f32 {
        self.options.x.min(if self.stations.w > 0.0 { self.stations.x } else { self.area.x })
    }

    /// 现在开着的界面能不能摆这一类。
    fn takes(uid: &str, st: Station) -> bool {
        match st {
            Station::None => false,
            Station::Craft(_) => uid == "crafting",
            Station::Furnace(u) => uid.strip_suffix("_fuel").unwrap_or(uid) == u,
        }
    }

    fn can(&self, e: usize, st: Station) -> Can {
        let entry = &table()[self.cats[self.sel].0].list[e];
        let mut have = self.have.clone();
        let mut lack = Vec::new();
        for (i, s) in entry.slots.iter().enumerate().filter(|(_, s)| s.role == Role::In && !s.items.is_empty()) {
            match s.items.iter().find(|i| have.get(&i.id).is_some_and(|&n| n > 0)) {
                Some(i) => *have.get_mut(&i.id).unwrap() -= 1,
                None => lack.push(i),
            }
        }
        match entry.place {
            Some(Place::Recipe(r)) => {
                if st == Station::Craft(2) && (r.w > 2 || r.h > 2 || r.key.len() > 4) {
                    Can::TooLarge
                } else if assign(&r.key, &self.have, 1).is_some() {
                    Can::Yes
                } else {
                    Can::Missing(lack)
                }
            }
            Some(Place::Fuel(_)) if lack.is_empty() => Can::Yes,
            _ => Can::Missing(lack),
        }
    }

    /// RecipesGui.updateLayout。items = 手上有的东西（物品栏和合成格）。
    pub fn layout(&mut self, gui: &mut Gui, st: Station, items: &[Cell], marked: &dyn Fn(usize, usize) -> bool, sort: [bool; 2]) {
        let t = table();
        let ci = self.cats[self.sel].0;
        let cat = &t[ci];
        if self.stamp != items {
            self.stamp = items.to_vec();
            self.have = stock(items.iter());
            self.order = None;
        }
        let takes = Self::takes(cat.uid, st);
        if self.order.is_none() {
            let mut l = self.cats[self.sel].1.clone();
            let rank = |&e: &usize| (!(sort[0] && marked(ci, e)), !(sort[1] && takes && t[ci].list[e].place.is_some() && self.can(e, st) == Can::Yes));
            l.sort_by_cached_key(rank);
            self.order = Some(l);
        }
        let (gw, gh) = gui.size;
        // 窗口：宽 198 起，高 175–350
        let full = (gh - 58.0).max(175.0);
        let h = full.min(350.0);
        let top = TAB + 21.0 + ((full - h) / 2.0).floor();
        let header = 2.0 + 2.0 + 13.0 + 2.0 + 13.0;
        self.w = if cat.w > 0.0 {
            cat.w
        } else {
            let s = format(&gui.tr("jei.count"), &["10000"]);
            38.0 + gui.text_width(&s)
        };
        let fit = |w: f32| ((gw - w) / 2.0).floor();
        let box_h = cat.h + 2.0 * EDGE;
        let buttons = takes as usize + cat.marks() as usize;
        let max_rows = (((box_h + 2.0) / 15.0).floor() as usize).max(1);
        let cols = buttons.div_ceil(max_rows) as f32;
        let full_w = self.w + 2.0 * EDGE + if buttons > 0 { 2.0 + cols * 13.0 + (cols - 1.0) * 2.0 } else { 0.0 };
        let w = 186f32.max(full_w);
        self.area = R::new(fit(w + 12.0), top, w + 12.0, h);
        let inner = R::new(self.area.x + 6.0, top + header + 2.0, w, h - header - 8.0);
        let rows = (((inner.h + 4.0) / (box_h + 4.0)).floor() as usize).max(1);
        let columns = (((w + 4.0) / (full_w + 4.0)).floor() as usize).clamp(1, 2);
        self.per = rows * columns;
        let order = self.order.as_ref().unwrap();
        self.first = self.first.min(order.len().saturating_sub(1)) / self.per * self.per;
        // 上面两行：类名、页码，两头是翻页键
        let (l, r) = (self.area.x + 6.0, self.area.right() - 19.0);
        self.nav = [R::new(l, top + 4.0, 13.0, 13.0), R::new(r, top + 4.0, 13.0, 13.0), R::new(l, top + 19.0, 13.0, 13.0), R::new(r, top + 19.0, 13.0, 13.0)];
        // 每条配方
        let col_w = ((w - (columns - 1) as f32 * 4.0) / columns as f32).floor();
        let gap = ((inner.h.max(box_h) - rows as f32 * box_h) / (rows + 1) as f32).floor();
        let body = self.w + 2.0 * EDGE;
        let shown: Vec<Shown> = order[self.first..]
            .iter()
            .take(self.per)
            .enumerate()
            .map(|(i, &e)| {
                let x = inner.x + (i % columns) as f32 * (col_w + 4.0);
                let x = x + if col_w > body + 2.0 * (full_w - body) { (col_w - body) / 2.0 } else { (col_w - full_w) / 2.0 }.floor();
                let y = inner.y + gap + (i / columns) as f32 * (box_h + gap);
                let at = (x + EDGE, y + EDGE);
                // 第一个在右下角，往上排
                let side = |k: usize| R::new(x + body + 2.0 + (k / max_rows) as f32 * 15.0, y + box_h - 13.0 - (k % max_rows) as f32 * 15.0, 13.0, 13.0);
                let place = takes && cat.list[e].place.is_some();
                Shown { entry: e, at, put: place.then(|| (side(0), self.can(e, st))), mark: cat.marks().then(|| side(place as usize)) }
            })
            .collect();
        self.shown = shown;
        // 左下：排序的两个开关；左上：用什么方块做
        self.options = R::new(self.area.x - 22.0, self.area.bottom() - 44.0, 28.0, 44.0);
        let n = cat.stations.len();
        self.stations = if n > 0 { R::new(self.area.x - 22.0, self.area.y, 28.0, 12.0 + n as f32 * 16.0) } else { R::default() };
        // 页签
        let strip = R::new(fit(198.0) + 2.0, top - 21.0, 194.0, TAB);
        self.per_tabs = ((strip.w / TAB) as usize).min(self.cats.len()).max(1);
        let pages = self.cats.len().div_ceil(self.per_tabs);
        let page = self.tab_page.unwrap_or(self.sel / self.per_tabs).min(pages - 1);
        self.tab_page = Some(page);
        self.tabs = (page * self.per_tabs..self.cats.len()).take(self.per_tabs).enumerate().map(|(i, k)| (R::new(strip.x + i as f32 * TAB, strip.y, TAB, TAB), k)).collect();
        self.tab_nav = if pages > 1 { R::new(strip.x, strip.y - 22.0, strip.w, 20.0) } else { R::default() };
    }

    fn tab_ends(&self) -> (R, R) {
        let n = self.tab_nav;
        (R { w: n.h, ..n }, R { x: n.right() - n.h, w: n.h, ..n })
    }

    fn station(&self, i: usize) -> R {
        R::new(self.stations.x + 6.0, self.stations.y + 6.0 + i as f32 * 16.0, 16.0, 16.0)
    }

    fn option(&self, i: usize) -> R {
        R::new(self.options.x + 6.0, self.options.y + 6.0 + i as f32 * 16.0, 16.0, 16.0)
    }

    /// 类名中间那一条（点了看全部配方）。
    fn title(&self) -> R {
        R::new(self.nav[0].right(), self.nav[0].y, self.nav[1].x - self.nav[0].right(), 13.0)
    }

    pub fn hit(&self, m: (f32, f32)) -> Option<Hit> {
        let cat = &table()[self.cats[self.sel].0];
        for (r, h) in self.nav.iter().zip([Hit::Category(-1), Hit::Category(1), Hit::RecipePage(-1), Hit::RecipePage(1)]) {
            if r.has(m) {
                return Some(h);
            }
        }
        let (a, b) = self.tab_ends();
        if a.has(m) || b.has(m) {
            return Some(Hit::TabPage(if a.has(m) { -1 } else { 1 }));
        }
        if let Some(t) = self.tabs.iter().find(|t| t.0.has(m)) {
            return Some(Hit::Tab(t.1));
        }
        if self.focus.is_some() && self.title().has(m) {
            return Some(Hit::Title);
        }
        if let Some(i) = (0..2).find(|&i| self.option(i).has(m)) {
            return Some(Hit::First(i));
        }
        if let Some(i) = (0..cat.stations.len()).find(|&i| self.station(i).has(m)) {
            return Some(Hit::Station(i));
        }
        for (i, s) in self.shown.iter().enumerate() {
            if s.put.as_ref().is_some_and(|p| p.0.has(m)) {
                return Some(Hit::Put(i));
            }
            if s.mark.is_some_and(|r| r.has(m)) {
                return Some(Hit::Mark(i));
            }
            let slots = &cat.list[s.entry].slots;
            let over = |k: &usize| !slots[*k].items.is_empty() && R::new(s.at.0 + slots[*k].x, s.at.1 + slots[*k].y, 16.0, 16.0).grow(if slots[*k].big { 0.0 } else { 1.0 }).has(m);
            if let Some(k) = (0..slots.len()).find(over) {
                return Some(Hit::Slot(i, k));
            }
        }
        None
    }

    /// 这一格现在显示哪个：查的就是它就一直显示它；和查的那一格一一对应的（染色之类）跟着它；别的一秒换一个。
    fn now(&self, e: usize, k: usize, time: Duration) -> Option<Stack> {
        let slots = &table()[self.cats[self.sel].0].list[e].slots;
        let items = &slots[k].items;
        if items.is_empty() {
            return None;
        }
        let find = |k: usize| {
            let (id, role) = self.focus?;
            let mut l = slots[k].items.iter().enumerate().filter(|s| slots[k].role == role && s.1.id == id);
            // 好几个都是它（各种颜色的烟火之星）：照样轮着显示
            l.next().filter(|_| l.next().is_none()).map(|x| x.0)
        };
        let i = find(k).or_else(|| (0..slots.len()).filter(|&j| slots[j].items.len() == items.len()).find_map(find));
        Some(items[i.unwrap_or(time.as_secs() as usize) % items.len()])
    }

    pub fn stack(&self, h: Hit, time: Duration) -> Option<Stack> {
        match h {
            Hit::Slot(i, k) => self.now(self.shown.get(i)?.entry, k, time),
            Hit::Station(i) => table()[self.cats[self.sel].0].stations.get(i).copied(),
            _ => None,
        }
    }

    pub fn draw(&self, gui: &mut Gui, cv: &mut Canvas, look: &Look, time: Duration, marked: &dyn Fn(usize, usize) -> bool, sort: [bool; 2]) {
        let t = table();
        let ci = self.cats[self.sel].0;
        let cat = &t[ci];
        nine(gui, cv, "gui_background", self.area, 16.0);
        for r in [self.title(), R { y: self.nav[2].y, ..self.title() }] {
            cv.fill(r.x, r.y, r.right(), r.bottom(), BAR);
        }
        let name = gui.tr(&cat.key());
        center(gui, cv, &name, self.title(), self.title().w - 28.0);
        center(gui, cv, &format!("{}/{}", self.first / self.per + 1, self.pages()), R { y: self.nav[2].y, ..self.title() }, 999.0);
        let many = [self.cats.len() > 1, self.pages() > 1];
        for (i, h) in [Hit::Category(-1), Hit::Category(1), Hit::RecipePage(-1), Hit::RecipePage(1)].into_iter().enumerate() {
            look.button(gui, cv, self.nav[i], h, if i % 2 == 0 { "arrow_previous" } else { "arrow_next" }, many[i / 2], false);
        }

        let ticks = (time.as_millis() / 50) as u64;
        for (i, s) in self.shown.iter().enumerate() {
            let e = &cat.list[s.entry];
            let (ox, oy) = s.at;
            nine(gui, cv, "single_recipe_background", R::new(ox, oy, self.w, cat.h).grow(EDGE), 16.0);
            for p in &e.parts {
                if let Part::Image(tex, x, y, [u, v, w, h]) = *p
                    && let Some(r) = gui.tex(tex)
                {
                    cv.blit_sub(r, ox + x, oy + y, w, h, u, v, w, h, WHITE);
                }
            }
            for (k, slot) in e.slots.iter().enumerate() {
                let (x, y) = (ox + slot.x, oy + slot.y);
                let (n, d) = if slot.big { ("output_slot", 5.0) } else { ("slot", 1.0) };
                if !slot.bare {
                    sprite(gui, cv, n, x - d, y - d);
                }
                if let Some(st) = self.now(s.entry, k, time) {
                    item(gui, cv, st, x, y, look.hover == Some(Hit::Slot(i, k)));
                    if slot.items.len() > 1 {
                        sprite(gui, cv, "list_badge", x + 8.0, y - 1.0);
                    }
                }
            }
            for p in &e.parts {
                self.part(gui, cv, p, (ox, oy), cat.h, ticks);
            }
            if e.shapeless && let Some(r) = gui.tex("jei/shapeless_icon") {
                cv.blit(r, ox + self.w - 8.0, oy, 8.0, 8.0);
            }
            if let Some((r, can)) = &s.put {
                look.button(gui, cv, *r, Hit::Put(i), "recipe_transfer", *can == Can::Yes, false);
                if let (Can::Missing(l), true) = (can, look.hover == Some(Hit::Put(i))) {
                    for s in l.iter().map(|&k| &e.slots[k]) {
                        cv.fill(ox + s.x, oy + s.y, ox + s.x + 16.0, oy + s.y + 16.0, 0x66FF_0000);
                    }
                }
            }
            if let Some(r) = s.mark {
                let on = marked(ci, s.entry);
                look.button(gui, cv, r, Hit::Mark(i), "recipe_bookmark", true, on);
                if on {
                    cv.fill(r.x, r.y, r.right(), r.bottom(), 0x1100_FF00);
                }
            }
        }

        nine(gui, cv, "recipe_options_tab", self.options, 8.0);
        for (i, icon) in ["bookmarks_first", "craftable_first"].into_iter().enumerate() {
            look.button(gui, cv, self.option(i), Hit::First(i), icon, true, sort[i]);
        }
        if self.stations.w > 0.0 {
            nine(gui, cv, "catalyst_tab", self.stations, 8.0);
            let r = self.stations;
            nine(gui, cv, "recipe_catalyst_slot_background", R::new(r.x + 5.0, r.y + 5.0, 18.0, r.h - 10.0), 4.0);
            for (i, s) in cat.stations.iter().enumerate() {
                let r = self.station(i);
                item(gui, cv, *s, r.x, r.y, look.hover == Some(Hit::Station(i)));
            }
        }
        for &(r, k) in &self.tabs {
            sprite(gui, cv, if k == self.sel { "tab_selected" } else { "tab_unselected" }, r.x, r.y);
            let c = &t[self.cats[k].0];
            gui.item(cv, c.icon, r.x + 4.0, r.y + 4.0, 0.0);
            if c.flame && let Some(f) = gui.tex("jei/flame") {
                cv.blit(f, r.x + 12.0, r.y + 12.0, 7.0, 7.0);
            }
        }
        if self.tab_nav.w > 0.0 {
            let (a, b) = self.tab_ends();
            cv.fill(a.right(), a.y, b.x, a.bottom(), BAR);
            center(gui, cv, &format!("{}/{}", self.tab_page.unwrap_or(0) + 1, self.cats.len().div_ceil(self.per_tabs)), self.tab_nav, 999.0);
            look.button(gui, cv, a, Hit::TabPage(-1), "arrow_previous", true, false);
            look.button(gui, cv, b, Hit::TabPage(1), "arrow_next", true, false);
        }
    }

    fn part(&self, gui: &mut Gui, cv: &mut Canvas, p: &Part, (ox, oy): (f32, f32), h: f32, ticks: u64) {
        let text = |gui: &mut Gui, cv: &mut Canvas, s: &str, r: R, bottom: bool| {
            let w = gui.text_width(s);
            let y = if bottom { r.bottom() - 9.0 } else { r.y + ((r.h - 9.0) / 2.0).round() };
            gui.text(cv, s, ox + r.x + ((r.w - w) / 2.0).round(), oy + y, DIM, false);
        };
        match *p {
            Part::Image(..) => {}
            Part::Fill(tex, x, y, [u, v, w, h], n, down) => {
                let k = (ticks % n.max(1) as u64) as f32 / n.max(1) as f32;
                let (pw, ph) = if down { (w, (h * k).floor()) } else { ((w * k).floor(), h) };
                if let Some(r) = gui.tex(tex).filter(|_| pw > 0.0 && ph > 0.0) {
                    cv.blit_sub(r, ox + x, oy + y, pw, ph, u, v, pw, ph, WHITE);
                }
            }
            Part::Fire(x, y) => {
                if let Some(r) = gui.tex("furniture/gui/jei2") {
                    cv.blit_sub(r, ox + x, oy + y, 40.0, 40.0, 120.0, (ticks / 2 % 3) as f32 * 40.0, 40.0, 40.0, WHITE);
                }
            }
            Part::Time(x, y, n) => {
                let s = format!("{}s", n as f32 / 20.0);
                let w = gui.text_width(&s);
                gui.text(cv, &s, ox + x - (w / 2.0).floor(), oy + y, DIM, false);
            }
            Part::Icon(x, y, s) => gui.item(cv, s, ox + x, oy + y, 0.0),
            Part::Arrow(x, y) => sprite(gui, cv, "recipe_arrow", ox + x, oy + y),
            Part::Plus(x, y) => sprite(gui, cv, "recipe_plus_sign", ox + x, oy + y),
            Part::Cook(x, y, n) => {
                sprite(gui, cv, "recipe_arrow", ox + x, oy + y);
                let w = (ticks % n as u64 * 22 / n as u64) as f32;
                if w > 0.0 && let Some(r) = gui.tex("jei/recipe_arrow_filled") {
                    cv.blit_sub(r, ox + x, oy + y, w, 16.0, 0.0, 0.0, w, 16.0, WHITE);
                }
            }
            Part::Flame(x, y, n) => {
                sprite(gui, cv, "flame_empty", ox + x, oy + y);
                let gone = (ticks % n as u64 * 14 / n as u64) as f32;
                if let Some(r) = gui.tex("jei/flame") {
                    cv.blit_sub(r, ox + x, oy + y + gone, 14.0, 14.0 - gone, 0.0, gone, 14.0, 14.0 - gone, WHITE);
                }
            }
            Part::Seconds(n) => {
                let s = format(&gui.tr("jei.seconds"), &[&n.to_string()]);
                text(gui, cv, &s, R::new(0.0, 0.0, self.w, h), true);
            }
            Part::Count(n) => {
                let s = format(&gui.tr("jei.count"), &[&((n * 100.0).round() / 100.0).to_string()]);
                text(gui, cv, &s, R::new(20.0, 0.0, self.w - 20.0, h), false);
            }
            Part::Chance(n) => {
                let s = format(&gui.tr("jei.chance"), &[&n.to_string()]);
                text(gui, cv, &s, R::new(24.0, 0.0, self.w - 24.0, h), false);
            }
        }
    }

    pub fn tooltip(&self, gui: &Gui, h: Hit, marked: &dyn Fn(usize, usize) -> bool, sort: [bool; 2]) -> Vec<(String, u32)> {
        let t = |k: &str, c: u32| (gui.tr(k), c);
        let ci = self.cats[self.sel].0;
        match h {
            Hit::Tab(i) => vec![t(&table()[self.cats[i].0].key(), WHITE)],
            Hit::Title => vec![t("jei.show_all", GRAY)],
            Hit::First(i) => vec![t(&format!("jei.sort{i}.{}", if sort[i] { "on" } else { "off" }), WHITE)],
            Hit::Mark(i) => vec![t(if marked(ci, self.shown[i].entry) { "jei.mark.remove" } else { "jei.mark.add" }, WHITE)],
            Hit::Put(i) => {
                let mut l = vec![t("jei.transfer", WHITE)];
                match &self.shown[i].put {
                    Some((_, Can::Missing(_))) => l.push(t("jei.missing", RED)),
                    Some((_, Can::TooLarge)) => l.push(t("jei.too_large", RED)),
                    _ => {}
                }
                l
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups() {
        let id = |n: &str| Stack::named(n, 1).unwrap().id;
        let uids = |v: &View| v.cats.iter().map(|c| table()[c.0].uid).collect::<Vec<_>>();
        let v = View::of(id("charcoal"), Role::Out).unwrap();
        assert_eq!(uids(&v), ["smelting"]); // 原版产出木炭的配方只有熔炼（VanillaRecipeProvider 的 LOGS_THAT_BURN）
        // 按产出查、跨好几类时按表里的顺序排：原版铁锭能合成（铁块拆、铁粒合），也能熔炼（粗铁、铁矿石）
        assert_eq!(uids(&View::of(id("iron_ingot"), Role::Out).unwrap()), ["crafting", "smelting"]);
        assert!(View::of(id("bedrock"), Role::Out).is_none());
        // 熔炉的用途：它自己烧的那两类整类都列，还有拿它合成的家具
        assert_eq!(uids(&View::of(id("furnace"), Role::In).unwrap()), ["smelting", "smelting_fuel", "crafting"]);
        // 能用任何木板的配方：查橡木就一直显示橡木
        let v = View::of(id("oak_planks"), Role::In).unwrap();
        let (c, l) = &v.cats[0];
        let stick = l.iter().position(|&e| table()[*c].list[e].out().unwrap().name() == "stick").unwrap();
        for s in [0, 5, 9] {
            assert_eq!(v.now(l[stick], 1, Duration::from_secs(s)).unwrap().name(), "oak_planks");
        }
    }

    #[test]
    fn plus_button() {
        let s = |n: &str, c: u8| Some(Stack::named(n, c).unwrap());
        let id = |n: &str| Stack::named(n, 1).unwrap().id;
        let mut v = View::of(id("chest"), Role::Out).unwrap();
        let e = v.cats[0].1[0];
        v.have = stock([s("oak_planks", 5), s("birch_planks", 3)].iter());
        assert!(v.can(e, Station::Craft(3)) == Can::Yes);
        assert!(v.can(e, Station::Craft(2)) == Can::TooLarge);
        v.have = stock([s("oak_planks", 6)].iter());
        assert!(matches!(v.can(e, Station::Craft(3)), Can::Missing(l) if l.len() == 2));
    }
}
