//! 配方窗口（JEI 的 RecipesGui）：上面是分类页签，中间一页几条配方，左边是用什么方块做，每条右边有 + 和书签。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::overlay::{BAR, GRAY, Hit, Look, R, RED, WHITE, center, fill, item, nine, part, sprite};
use crate::recipes::Table;
use modapi::client::GuiGraphics;
use modapi::client::overlay::{RecipeSource, Station};
use modapi::client::recipe_view::{Part, Place, Role};
use modapi::{BlockId, Slot, Stack};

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
    table: Arc<Table>,
    /// 查的是什么；None = 全部配方。
    focus: Option<(BlockId, Role)>,
    /// (哪一类, 这一类里的哪几条)。
    cats: Vec<(usize, Vec<usize>)>,
    sel: usize,
    first: usize,
    /// 这一类排好序的；None = 要重排。
    order: Option<Vec<usize>>,
    stamp: Vec<Slot>,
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
    fn new(table: Arc<Table>, focus: Option<(BlockId, Role)>, cats: Vec<(usize, Vec<usize>)>) -> Option<Self> {
        (!cats.is_empty()).then(|| Self {
            table,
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
    pub fn of(table: Arc<Table>, id: BlockId, role: Role) -> Option<Self> {
        let t = &table.categories;
        let station = |c: usize| role == Role::In && t[c].stations.iter().any(|s| s.id == id);
        let whole = (0..t.len()).filter(|&c| station(c)).map(|c| (c, (0..t[c].list.len()).collect::<Vec<_>>()));
        let some = (0..t.len()).filter(|&c| !station(c)).map(|c| (c, (0..t[c].list.len()).filter(|&e| t[c].list[e].has(id, role)).collect::<Vec<_>>()));
        let cats = whole.chain(some).filter(|c| !c.1.is_empty()).collect();
        Self::new(table, Some((id, role)), cats)
    }

    /// 这几类的全部配方。
    pub fn all(table: Arc<Table>, uids: &[&str]) -> Option<Self> {
        let t = &table.categories;
        let cats = uids.iter().filter_map(|u| t.iter().position(|c| c.uid == *u)).map(|c| (c, (0..t[c].list.len()).collect())).collect();
        Self::new(table, None, cats)
    }

    /// 所有类的全部配方，停在现在这一类。
    pub fn everything(&self) -> Option<Self> {
        self.focus?;
        let mut v = Self::all(self.table.clone(), &self.table.categories.iter().map(|c| c.uid).collect::<Vec<_>>())?;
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
        // 下一次排版前不能用旧页的条目下标访问新分类。
        self.shown.clear();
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
        matches!(s.put, Some((_, Can::Yes))).then(|| self.table.categories[self.cats[self.sel].0].list[s.entry].place).flatten()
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

    fn can(&self, e: usize, st: Station, src: &dyn RecipeSource) -> Can {
        let entry = &self.table.categories[self.cats[self.sel].0].list[e];
        let mut have = self.have.clone();
        let mut lack = Vec::new();
        for (i, s) in entry.slots.iter().enumerate().filter(|(_, s)| s.role == Role::In && !s.items.is_empty()) {
            match s.items.iter().find(|i| have.get(&i.id).is_some_and(|&n| n > 0)) {
                Some(i) => *have.entry(i.id).or_default() -= 1,
                None => lack.push(i),
            }
        }
        let recipe = match entry.place {
            Some(Place::Recipe(r)) => Some(r),
            Some(Place::WorldRecipe(i)) => self.table.world.book.get(i as usize),
            Some(Place::Fuel(_)) if lack.is_empty() => return Can::Yes,
            _ => None,
        };
        if let Some(r) = recipe {
            if st == Station::Craft(2) && (r.w > 2 || r.h > 2 || r.key.len() > 4) {
                return Can::TooLarge;
            }
            if src.can_craft(r, &self.have) {
                return Can::Yes;
            }
        }
        Can::Missing(lack)
    }

    /// RecipesGui.updateLayout。items = 手上有的东西（物品栏和合成格）。
    pub fn layout(&mut self, g: &mut dyn GuiGraphics, st: Station, items: &[Slot], src: &dyn RecipeSource, marked: &dyn Fn(usize, usize) -> bool, sort: [bool; 2]) {
        let t = &self.table.categories;
        let ci = self.cats[self.sel].0;
        let cat = &t[ci];
        if self.stamp != items {
            self.stamp = items.to_vec();
            self.have = src.count(items);
            self.order = None;
        }
        let takes = Self::takes(cat.uid, st);
        if self.order.is_none() {
            let mut l = self.cats[self.sel].1.clone();
            let rank = |&e: &usize| (!(sort[0] && marked(ci, e)), !(sort[1] && takes && t[ci].list[e].place.is_some() && self.can(e, st, src) == Can::Yes));
            l.sort_by_cached_key(rank);
            self.order = Some(l);
        }
        let (gw, gh) = (g.gui_width() as f32, g.gui_height() as f32);
        // 窗口：宽 198 起，高 175–350
        let full = (gh - 58.0).max(175.0);
        let h = full.min(350.0);
        let top = TAB + 21.0 + ((full - h) / 2.0).floor();
        let header = 2.0 + 2.0 + 13.0 + 2.0 + 13.0;
        self.w = if cat.w > 0.0 {
            cat.w
        } else {
            let s = g.translate("jei.count", &["10000"]);
            38.0 + g.text_width(&s) as f32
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
                Shown { entry: e, at, put: place.then(|| (side(0), self.can(e, st, src))), mark: cat.marks().then(|| side(place as usize)) }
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
        let cat = &self.table.categories[self.cats[self.sel].0];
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
        let slots = &self.table.categories[self.cats[self.sel].0].list[e].slots;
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
        Some(items[i.unwrap_or(time.as_secs() as usize) % items.len()].clone())
    }

    pub fn stack(&self, h: Hit, time: Duration) -> Option<Stack> {
        match h {
            Hit::Slot(i, k) => self.now(self.shown.get(i)?.entry, k, time),
            Hit::Station(i) => self.table.categories[self.cats[self.sel].0].stations.get(i).cloned(),
            _ => None,
        }
    }

    pub fn draw(&self, g: &mut dyn GuiGraphics, look: &Look, time: Duration, marked: &dyn Fn(usize, usize) -> bool, sort: [bool; 2]) {
        let t = &self.table.categories;
        let ci = self.cats[self.sel].0;
        let cat = &t[ci];
        nine(g, "gui_background", self.area, 16.0);
        for r in [self.title(), R { y: self.nav[2].y, ..self.title() }] {
            fill(g, r.x, r.y, r.right(), r.bottom(), BAR);
        }
        let name = g.translate(&cat.title, &[]);
        center(g, &name, self.title(), self.title().w - 28.0);
        center(g, &format!("{}/{}", self.first / self.per + 1, self.pages()), R { y: self.nav[2].y, ..self.title() }, 999.0);
        let many = [self.cats.len() > 1, self.pages() > 1];
        for (i, h) in [Hit::Category(-1), Hit::Category(1), Hit::RecipePage(-1), Hit::RecipePage(1)].into_iter().enumerate() {
            look.button(g, self.nav[i], h, if i % 2 == 0 { "arrow_previous" } else { "arrow_next" }, many[i / 2], false);
        }

        let ticks = (time.as_millis() / 50) as u64;
        for (i, s) in self.shown.iter().enumerate() {
            let e = &cat.list[s.entry];
            let (ox, oy) = s.at;
            nine(g, "single_recipe_background", R::new(ox, oy, self.w, cat.h).grow(EDGE), 16.0);
            for p in &e.parts {
                if let Part::Image(tex, x, y, uv) = *p {
                    image(g, tex, ox + x, oy + y, uv);
                }
            }
            for (k, slot) in e.slots.iter().enumerate() {
                let (x, y) = (ox + slot.x, oy + slot.y);
                let (n, d) = if slot.big { ("output_slot", 5.0) } else { ("slot", 1.0) };
                if !slot.bare {
                    sprite(g, n, x - d, y - d);
                }
                if let Some(st) = self.now(s.entry, k, time) {
                    item(g, st, x, y, look.hover == Some(Hit::Slot(i, k)));
                    if slot.items.len() > 1 {
                        sprite(g, "list_badge", x + 8.0, y - 1.0);
                    }
                }
            }
            for p in &e.parts {
                self.part(g, p, (ox, oy), cat.h, ticks);
            }
            if e.shapeless {
                g.blit_sprite("jei:shapeless_icon", (ox + self.w - 8.0) as i32, oy as i32, 8, 8, WHITE);
            }
            if let Some((r, can)) = &s.put {
                look.button(g, *r, Hit::Put(i), "recipe_transfer", *can == Can::Yes, false);
                if let (Can::Missing(l), true) = (can, look.hover == Some(Hit::Put(i))) {
                    for s in l.iter().map(|&k| &e.slots[k]) {
                        fill(g, ox + s.x, oy + s.y, ox + s.x + 16.0, oy + s.y + 16.0, 0x66FF_0000);
                    }
                }
            }
            if let Some(r) = s.mark {
                let on = marked(ci, s.entry);
                look.button(g, r, Hit::Mark(i), "recipe_bookmark", true, on);
                if on {
                    fill(g, r.x, r.y, r.right(), r.bottom(), 0x1100_FF00);
                }
            }
        }

        nine(g, "recipe_options_tab", self.options, 8.0);
        for (i, icon) in ["bookmarks_first", "craftable_first"].into_iter().enumerate() {
            look.button(g, self.option(i), Hit::First(i), icon, true, sort[i]);
        }
        if self.stations.w > 0.0 {
            nine(g, "catalyst_tab", self.stations, 8.0);
            let r = self.stations;
            nine(g, "recipe_catalyst_slot_background", R::new(r.x + 5.0, r.y + 5.0, 18.0, r.h - 10.0), 4.0);
            for (i, s) in cat.stations.iter().enumerate() {
                let r = self.station(i);
                item(g, s.clone(), r.x, r.y, look.hover == Some(Hit::Station(i)));
            }
        }
        for &(r, k) in &self.tabs {
            sprite(g, if k == self.sel { "tab_selected" } else { "tab_unselected" }, r.x, r.y);
            let c = &t[self.cats[k].0];
            g.item(&c.icon, (r.x + 4.0) as i32, (r.y + 4.0) as i32);
            if c.flame {
                g.blit_sprite("jei:flame", (r.x + 12.0) as i32, (r.y + 12.0) as i32, 7, 7, WHITE);
            }
        }
        if self.tab_nav.w > 0.0 {
            let (a, b) = self.tab_ends();
            fill(g, a.right(), a.y, b.x, a.bottom(), BAR);
            center(g, &format!("{}/{}", self.tab_page.unwrap_or(0) + 1, self.cats.len().div_ceil(self.per_tabs)), self.tab_nav, 999.0);
            look.button(g, a, Hit::TabPage(-1), "arrow_previous", true, false);
            look.button(g, b, Hit::TabPage(1), "arrow_next", true, false);
        }
    }

    fn part(&self, g: &mut dyn GuiGraphics, p: &Part, (ox, oy): (f32, f32), h: f32, ticks: u64) {
        let text = |g: &mut dyn GuiGraphics, s: &str, r: R, bottom: bool| {
            let w = g.text_width(s) as f32;
            let y = if bottom { r.bottom() - 9.0 } else { r.y + ((r.h - 9.0) / 2.0).round() };
            g.text(s, (ox + r.x + ((r.w - w) / 2.0).round()) as i32, (oy + y) as i32, DIM, false);
        };
        match *p {
            Part::Image(..) => {}
            Part::Fill(tex, x, y, [u, v, w, h], n, down) => {
                let k = (ticks % n.max(1) as u64) as f32 / n.max(1) as f32;
                let (pw, ph) = if down { (w, (h * k).floor()) } else { ((w * k).floor(), h) };
                if pw > 0.0 && ph > 0.0 {
                    image(g, tex, ox + x, oy + y, [u, v, pw, ph]);
                }
            }
            Part::Frames(tex, x, y, [u, v, w, h], n, each) => {
                let k = (ticks / each.max(1) as u64 % n.max(1) as u64) as f32;
                image(g, tex, ox + x, oy + y, [u, v + k * h, w, h]);
            }
            Part::Time(x, y, n) => {
                let s = format!("{}s", n as f32 / 20.0);
                let w = g.text_width(&s) as f32;
                g.text(&s, (ox + x - (w / 2.0).floor()) as i32, (oy + y) as i32, DIM, false);
            }
            Part::Icon(x, y, ref s) => g.item(s, (ox + x) as i32, (oy + y) as i32),
            Part::Arrow(x, y) => sprite(g, "recipe_arrow", ox + x, oy + y),
            Part::Plus(x, y) => sprite(g, "recipe_plus_sign", ox + x, oy + y),
            Part::Cook(x, y, n) => {
                sprite(g, "recipe_arrow", ox + x, oy + y);
                let period = u64::from(n.max(1));
                let w = (ticks % period * 22 / period) as f32;
                if w > 0.0 {
                    part(g, "recipe_arrow_filled", ox + x, oy + y, [0.0, 0.0, w, 16.0]);
                }
            }
            Part::Flame(x, y, n) => {
                sprite(g, "flame_empty", ox + x, oy + y);
                let period = u64::from(n.max(1));
                let gone = (ticks % period * 14 / period) as f32;
                part(g, "flame", ox + x, oy + y + gone, [0.0, gone, 14.0, 14.0 - gone]);
            }
            Part::Seconds(n) => {
                let s = g.translate("jei.seconds", &[&n.to_string()]);
                text(g, &s, R::new(0.0, 0.0, self.w, h), true);
            }
            Part::Count(n) => {
                let s = g.translate("jei.count", &[&((n * 100.0).round() / 100.0).to_string()]);
                text(g, &s, R::new(20.0, 0.0, self.w - 20.0, h), false);
            }
            Part::Chance(n) => {
                let s = g.translate("jei.chance", &[&n.to_string()]);
                text(g, &s, R::new(24.0, 0.0, self.w - 24.0, h), false);
            }
        }
    }

    pub fn tooltip(&self, g: &mut dyn GuiGraphics, h: Hit, marked: &dyn Fn(usize, usize) -> bool, sort: [bool; 2]) -> Vec<(String, u32)> {
        let mut t = |k: &str, c: u32| (g.translate(k, &[]), c);
        let ci = self.cats[self.sel].0;
        match h {
            Hit::Tab(i) => vec![t(&self.table.categories[self.cats[i].0].title, WHITE)],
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

/// 分类自己的 256×256 贴图里的一块。
fn image(g: &mut dyn GuiGraphics, tex: &str, x: f32, y: f32, [u, v, w, h]: [f32; 4]) {
    g.blit(tex, x as i32, y as i32, u, v, w as i32, h as i32, 256, 256, WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;

    // world-recipes / 玩家看到的配方 / 重载时查询和摆放一起切换。
    #[test]
    fn 世界配方按原料和产物都能查到同一个摆放下标() {
        let hooks = modtest::sim::hooks::Hooks::empty();
        let pack = modtest::RulesDir::new();
        std::fs::create_dir_all(pack.path().join("data/world_test/recipe")).unwrap();
        pack.write("data/world_test/recipe/pair.json", r#"{"type":"minecraft:crafting_shaped","pattern":["DD"],"key":{"D":"minecraft:dirt"},"result":{"id":"minecraft:bedrock"}}"#);
        let mut cmd = modtest::sim::commands::Commands::new(None, &hooks);
        cmd.load_packs(vec![modtest::modjar::pack::Pack::open(pack.path()).unwrap()], &hooks);
        let table = Arc::new(Table::new(&Fake, cmd.world_rules().clone()));
        let id = |n: &str| Stack::named(n, 1).unwrap().id;
        let out = View::of(table.clone(), id("bedrock"), Role::Out).unwrap();
        let (cat, entries) = &out.cats[0];
        let entry = &table.categories[*cat].list[entries[0]];
        let Some(Place::WorldRecipe(i)) = entry.place else { panic!("缺少世界配方下标") };
        assert_eq!(table.world.book[i as usize].key, [vec![id("dirt")].into_boxed_slice(), vec![id("dirt")].into_boxed_slice()]);
        let uses = View::of(table.clone(), id("dirt"), Role::In).unwrap();
        assert!(uses.cats.iter().any(|(c, list)| c == cat && list.contains(&entries[0])));
        cmd.load_packs(vec![], &hooks);
        let next = Arc::new(Table::new(&Fake, cmd.world_rules().clone()));
        assert!(View::of(next, id("bedrock"), Role::Out).is_none());
    }

    #[test]
    fn lookups() {
        let table = Arc::new(Table::new(&Fake, Fake.world_recipes()));
        let id = |n: &str| Stack::named(n, 1).unwrap().id;
        let uids = |v: &View| v.cats.iter().map(|c| v.table.categories[c.0].uid).collect::<Vec<_>>();
        let v = View::of(table.clone(), id("charcoal"), Role::Out).unwrap();
        assert_eq!(uids(&v), ["smelting"]); // 原版产出木炭的配方只有熔炼（VanillaRecipeProvider 的 LOGS_THAT_BURN）
        // 按产出查、跨好几类时按表里的顺序排：原版铁锭能合成（铁块拆、铁粒合），也能熔炼（粗铁、铁矿石）
        assert_eq!(uids(&View::of(table.clone(), id("iron_ingot"), Role::Out).unwrap()), ["crafting", "smelting"]);
        assert!(View::of(table.clone(), id("bedrock"), Role::Out).is_none());
        // 熔炉的用途：它自己烧的那两类整类都列，还有拿它合成的（合成那类在表里更靠前，工作站的照样排前面）
        assert_eq!(uids(&View::of(table.clone(), id("furnace"), Role::In).unwrap()), ["smelting", "smelting_fuel", "crafting"]);
        // 能用任何木板的配方：查橡木就一直显示橡木
        let v = View::of(table, id("oak_planks"), Role::In).unwrap();
        let (c, l) = &v.cats[0];
        let stick = l.iter().position(|&e| v.table.categories[*c].list[e].out().unwrap().name() == "stick").unwrap();
        for s in [0, 5, 9] {
            assert_eq!(v.now(l[stick], 1, Duration::from_secs(s)).unwrap().name(), "oak_planks");
        }
    }

    #[test]
    fn plus_button() {
        let table = Arc::new(Table::new(&Fake, Fake.world_recipes()));
        let s = |n: &str, c: u8| Some(Stack::named(n, c).unwrap());
        let id = |n: &str| Stack::named(n, 1).unwrap().id;
        let mut v = View::of(table, id("chest"), Role::Out).unwrap();
        let e = v.cats[0].1[0];
        v.have = Fake.count(&[s("oak_planks", 5), s("birch_planks", 3)]);
        assert!(v.can(e, Station::Craft(3), &Fake) == Can::Yes);
        assert!(v.can(e, Station::Craft(2), &Fake) == Can::TooLarge);
        v.have = Fake.count(&[s("oak_planks", 6)]);
        assert!(matches!(v.can(e, Station::Craft(3), &Fake), Can::Missing(l) if l.len() == 2));
    }
}
