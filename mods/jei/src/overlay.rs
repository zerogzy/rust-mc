//! 右边的物品列表、搜索框，左边的书签和查询历史，配方窗口在 view.rs。外观、尺寸、操作照 JEI。
//! 排版每帧重算（很便宜），输入用上一帧排好的位置；搜索结果、能不能做只在变了的时候算。

use crate::config::{Config, full_name};
use crate::recipes::Table;
use crate::search::{Name, Query};
use crate::view::View;
use crate::{Dir, sprite_size};
use modapi::building::world::blocks::ITEM_BASE;
use modapi::client::edit_box::EditBox;
use modapi::client::key::KeyInput;
use modapi::client::overlay::{ContainerOverlay, ContainerView, OverlayCtx, RecipeSource};
use modapi::client::recipe_view::Role;
use modapi::client::screen::{ScreenCtx, Screens};
use modapi::client::{GuiGraphics, MOUSE_LEFT, MOUSE_MIDDLE, MOUSE_RIGHT};
use modapi::{BlockId, Stack, reg};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

pub const WHITE: u32 = 0xFFFF_FFFF;
pub const GRAY: u32 = 0xFFAA_AAAA;
const GOLD: u32 = 0xFFFF_AA00;
pub const RED: u32 = 0xFFFF_5555;
/// 翻页条的底色。
pub const BAR: u32 = 0x3000_0000;

// 键码（USB HID）
const KEY_A: i32 = 4;
const KEY_F: i32 = 9;
const KEY_O: i32 = 18;
const KEY_R: i32 = 21;
const KEY_U: i32 = 24;
const ENTER: i32 = 40;
const ESCAPE: i32 = 41;
const BACKSPACE: i32 = 42;
const PAGE_UP: i32 = 75;
const PAGE_DOWN: i32 = 78;
const NUMPAD_ENTER: i32 = 88;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn has(self, m: (f32, f32)) -> bool {
        m.0 >= self.x && m.1 >= self.y && m.0 < self.right() && m.1 < self.bottom()
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn grow(self, d: f32) -> Self {
        Self::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }
}

/// 一页一页翻的格子（IngredientGridWithNavigation）。
#[derive(Default)]
struct Grid {
    area: R,
    nav: R,
    cols: usize,
    rows: usize,
    first: usize,
    count: usize,
}

impl Grid {
    /// 放进 area 这一块（四边各留 6 像素，上面留出翻页条）；东西少就只占用得着的几行。
    fn place(&mut self, area: R, right: bool, count: usize, max_rows: usize) {
        let inner = R::new(area.x + 6.0, area.y + 28.0, area.w - 12.0, area.h - 34.0);
        let fit = |v: f32, max: usize| ((v / 18.0).floor().max(0.0) as usize).min(max);
        (self.cols, self.rows, self.count) = (fit(inner.w, 9), fit(inner.h, max_rows), count);
        if self.cols < 2 || self.rows == 0 {
            (self.rows, self.area, self.nav) = (0, R::default(), R::default());
            return;
        }
        self.rows = self.rows.min(count.div_ceil(self.cols).max(1));
        let w = self.cols as f32 * 18.0;
        self.area = R::new(if right { inner.right() - w } else { inner.x }, inner.y, w, self.rows as f32 * 18.0);
        self.nav = R::new(self.area.x, inner.y - 22.0, w, 20.0);
        self.first = self.first.min(count.saturating_sub(1)) / self.per() * self.per();
    }

    fn per(&self) -> usize {
        (self.cols * self.rows).max(1)
    }

    fn pages(&self) -> usize {
        self.count.div_ceil(self.per()).max(1)
    }

    fn turn(&mut self, dir: i32) {
        let page = (self.first / self.per()) as i32 + dir;
        self.first = page.rem_euclid(self.pages() as i32) as usize * self.per();
    }

    /// 这一页的格子和各自是第几个。
    fn shown(&self) -> impl Iterator<Item = (R, usize)> + use<> {
        let (a, cols, first) = (self.area, self.cols, self.first);
        let n = (cols * self.rows).min(self.count.saturating_sub(first));
        (0..n).map(move |i| (R::new(a.x + (i % cols) as f32 * 18.0, a.y + (i / cols) as f32 * 18.0, 18.0, 18.0), first + i))
    }

    fn at(&self, m: (f32, f32)) -> Option<usize> {
        self.shown().find(|s| s.0.has(m)).map(|s| s.1)
    }

    fn prev(&self) -> R {
        R { w: self.nav.h, ..self.nav }
    }

    fn next(&self) -> R {
        R { x: self.nav.right() - self.nav.h, w: self.nav.h, ..self.nav }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    List,
    Marks,
    History,
}

/// 点到的是什么。按下和松开在同一个东西上才算。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Search,
    Config,
    MarkButton,
    HistoryButton,
    Page(Which, i32),
    Item(Which, usize),
    /// 界面上的进度箭头：看这一类的全部配方。
    Arrow,
    Category(i32),
    RecipePage(i32),
    TabPage(i32),
    Tab(usize),
    Title,
    First(usize),
    /// 这一页第几条的 +、书签、第几格。
    Put(usize),
    Mark(usize),
    Slot(usize, usize),
    Station(usize),
    /// 占着地方，但没什么可点。
    Blank,
}

struct Mark {
    name: String,
    stack: Stack,
    recipe: Option<(usize, usize)>,
}

pub struct Jei {
    dir: Dir,
    screens: Screens,
    cfg: Config,
    /// 设置从文件里读过了。
    cfg_read: bool,
    /// cfg 改过，关界面时存。
    dirty: bool,
    recipes: Option<Arc<Table>>,
    items: Vec<BlockId>,
    names: Vec<Name>,
    /// 搜索结果（items 的下标）和它是按哪个词算的。
    found: Vec<usize>,
    found_for: Option<String>,
    search: EditBox,
    typing: bool,
    grids: [Grid; 3],
    marks: Vec<Mark>,
    marks_read: bool,
    history: Vec<Stack>,
    bar: R,
    config: R,
    buttons: [R; 2],
    press: Option<(Hit, i32)>,
    view: Option<View>,
    back: Vec<View>,
    arrow: Option<(R, Vec<&'static str>)>,
    /// 自测视图要看的，下一次排版时照办（那时配方表才建好）。
    ask: Option<(BlockId, Role)>,
    start: Instant,
}

const GRIDS: [Which; 3] = [Which::List, Which::Marks, Which::History];

fn marked(marks: &[Mark], c: usize, e: usize) -> bool {
    marks.iter().any(|m| m.recipe == Some((c, e)))
}

impl Jei {
    pub fn new(dir: Dir, screens: Screens) -> Self {
        Self {
            dir,
            screens,
            cfg: Config::default(),
            cfg_read: false,
            dirty: false,
            recipes: None,
            items: Vec::new(),
            names: Vec::new(),
            found: Vec::new(),
            found_for: None,
            search: EditBox::new("", 128),
            typing: false,
            grids: Default::default(),
            marks: Vec::new(),
            marks_read: false,
            history: Vec::new(),
            bar: R::default(),
            config: R::default(),
            buttons: [R::default(); 2],
            press: None,
            view: None,
            back: Vec::new(),
            arrow: None,
            ask: None,
            start: Instant::now(),
        }
    }

    /// 回到原来的界面；界面关了也叫它。
    fn close(&mut self) {
        (self.view, self.press, self.typing) = (None, None, false);
        self.back.clear();
    }

    /// 配方窗口开着（盖住原来的界面）。
    fn open(&self) -> bool {
        self.view.is_some()
    }

    /// 点物品是直接拿，不是看配方。
    fn cheating(&self, creative: bool) -> bool {
        self.cfg.cheat && creative
    }

    fn click(&self) {
        self.screens.play_down_sound();
    }

    // ---------------- 排版 ----------------

    /// 换表时清掉所有从上一份配方书派生的界面状态。
    fn refresh_recipes(&mut self, src: &dyn RecipeSource) {
        let world = src.world_recipes();
        if self.recipes.as_ref().is_some_and(|t| t.world.same(&world)) {
            return;
        }
        self.close();
        self.names.clear();
        self.items.clear();
        self.found.clear();
        self.found_for = None;
        self.marks.clear();
        self.marks_read = false;
        self.history.clear();
        self.grids = Default::default();
        self.recipes = Some(Arc::new(Table::new(src, world)));
    }

    /// 设置、名字表（每次打开界面重取，换了语言也对）、书签、搜索结果。
    fn refresh(&mut self, g: &mut dyn GuiGraphics, src: &dyn RecipeSource) {
        self.refresh_recipes(src);
        if !self.cfg_read
            && let Some(d) = self.dir.lock().unwrap_or_else(|e| e.into_inner()).as_deref()
        {
            self.cfg_read = true;
            self.cfg = Config::load(d);
        }
        if self.names.is_empty() {
            self.items = src.items();
            let mut tags: HashMap<BlockId, Vec<Arc<str>>> = HashMap::new();
            for (t, l) in self.recipes.as_ref().unwrap().world.tags() {
                let tag: Arc<str> = Arc::from(t);
                l.iter().for_each(|&i| tags.entry(i).or_default().push(tag.clone()));
            }
            let mut name = |&id: &BlockId| {
                let mut tags = tags.remove(&id).unwrap_or_default();
                // 放得下方块、但有自己编号的物品（米种出水稻）没有方块状态可查
                if id < ITEM_BASE {
                    tags.extend(reg().tag_names(id).map(Arc::from));
                }
                let s = Stack::new(id, 1);
                Name { local: g.item_name(&s).to_lowercase(), id: s.name(), tags }
            };
            self.names = self.items.iter().map(&mut name).collect();
            self.found_for = None;
        }
        if !self.marks_read {
            self.marks_read = true;
            let table = self.recipes.as_ref().unwrap();
            let read = |n: &String| {
                let recipe = if n.contains('/') { Some(table.find(n)?) } else { None };
                let stack = match recipe {
                    Some((c, e)) => table.categories[c].list[e].out()?,
                    None => Stack::new(reg().item(n)?, 1),
                };
                Some(Mark { name: n.clone(), stack, recipe })
            };
            self.marks = self.cfg.list.iter().filter_map(read).collect();
        }
        let text = self.search.value();
        if self.found_for.as_ref() != Some(&text) {
            let q = Query::parse(&text);
            self.found = (0..self.names.len()).filter(|&i| q.hit(&self.names[i])).collect();
            if self.found_for.is_some() {
                self.grids[0].first = 0;
            }
            self.search.color = if self.found.is_empty() { 0xFFFF_0000 } else { WHITE };
            self.found_for = Some(text);
        }
    }

    fn visible(&self, w: Which) -> bool {
        let g = &self.grids[w as usize];
        self.cfg.show && (w != Which::Marks || self.cfg.marks) && g.rows > 0 && g.count > 0
    }

    fn hit(&self, m: (f32, f32)) -> Option<Hit> {
        if self.cfg.show && self.bar.has(m) {
            return Some(Hit::Search);
        }
        if self.config.has(m) {
            return Some(Hit::Config);
        }
        for (r, h) in self.buttons.iter().zip([Hit::MarkButton, Hit::HistoryButton]) {
            if r.has(m) {
                return Some(h);
            }
        }
        for w in GRIDS.into_iter().filter(|&w| self.visible(w)) {
            let g = &self.grids[w as usize];
            if g.prev().has(m) {
                return Some(Hit::Page(w, -1));
            }
            if g.next().has(m) {
                return Some(Hit::Page(w, 1));
            }
            if let Some(i) = g.at(m) {
                return Some(Hit::Item(w, i));
            }
            if g.area.has(m) || g.nav.has(m) {
                return Some(Hit::Blank);
            }
        }
        match &self.view {
            Some(v) => Some(v.hit(m).unwrap_or(Hit::Blank)),
            None => self.arrow.as_ref().filter(|a| a.0.has(m)).map(|_| Hit::Arrow),
        }
    }

    /// 这个位置上的东西，以及它是不是一条收藏的配方。
    fn stack_of(&self, h: Hit) -> Option<(Stack, Option<(usize, usize)>)> {
        let plain = |s: Stack| (s, None);
        match h {
            Hit::Item(Which::List, i) => Some(plain(Stack::new(self.items[*self.found.get(i)?], 1))),
            Hit::Item(Which::Marks, i) => self.marks.get(i).map(|m| (m.stack.clone(), m.recipe)),
            Hit::Item(Which::History, i) => self.history.get(i).cloned().map(plain),
            Hit::Slot(..) | Hit::Station(_) => self.view.as_ref()?.stack(h, self.start.elapsed()).map(plain),
            _ => None,
        }
    }

    // ---------------- 查配方 ----------------

    fn show_view(&mut self, v: Option<View>) -> bool {
        let Some(v) = v else { return false };
        if let Some(old) = self.view.replace(v) {
            self.back.push(old);
        }
        self.click();
        true
    }

    /// 怎么做（Out）/ 能做什么（In）。收藏的配方直接翻到那一条。
    fn look(&mut self, s: Stack, role: Role, recipe: Option<(usize, usize)>) {
        let Some(table) = self.recipes.clone() else { return };
        if !self.show_view(View::of(table, s.id, role)) {
            return;
        }
        self.history.retain(|h| h.id != s.id);
        self.history.insert(0, Stack::new(s.id, 1));
        self.history.truncate(100);
        if let (Role::Out, Some((c, e)), Some(v)) = (role, recipe, &mut self.view) {
            v.go(c, e);
        }
    }

    fn toggle_mark(&mut self, name: String, stack: Stack, recipe: Option<(usize, usize)>) {
        match self.marks.iter().position(|m| m.name == name) {
            Some(i) => {
                self.marks.remove(i);
                self.cfg.list.retain(|n| *n != name);
            }
            None => {
                // 保留当前世界里找不到、换回原世界还能用的书签。
                self.cfg.list.push(name.clone());
                self.marks.push(Mark { name, stack, recipe });
            }
        }
        self.dirty = true;
        if let Some(v) = &mut self.view {
            v.resort();
        }
    }

    fn mark_recipe(&mut self, c: usize, e: usize) {
        let Some(cat) = self.recipes.as_ref().and_then(|t| t.categories.get(c)) else { return };
        if let Some(entry) = cat.list.get(e)
            && let Some(s) = entry.out()
        {
            self.toggle_mark(entry.key(cat.uid), s, Some((c, e)));
        }
    }

    // ---------------- 输入 ----------------

    fn act(&mut self, h: Hit, button: i32, cx: &mut OverlayCtx) {
        let (creative, carried, shift) = (cx.view.creative, cx.view.carried.clone(), cx.view.shift);
        let cheat = self.cheating(creative);
        let panel = matches!(h, Hit::Item(..) | Hit::Blank) && !self.open();
        if cheat && panel && carried.clone().is_some_and(|a| self.stack_of(h).is_none_or(|(b, _)| !a.same(&b))) {
            cx.actions.set_creative_carried(None); // 点在列表上 = 删掉手上的
            return;
        }
        if let Some((s, recipe)) = self.stack_of(h) {
            if cheat && recipe.is_none() && matches!(h, Hit::Item(..)) {
                let full = button == MOUSE_MIDDLE || button == MOUSE_LEFT && shift;
                let n = carried.map_or(0, |c| c.count);
                cx.actions.set_creative_carried(s.with(if full { s.max() } else { (n + 1).min(s.max()) }));
                return;
            }
            match button {
                MOUSE_LEFT => self.look(s, Role::Out, recipe),
                MOUSE_RIGHT => self.look(s, Role::In, None),
                _ => {}
            }
            return;
        }
        if button != MOUSE_LEFT {
            return;
        }
        let mut click = true;
        match h {
            Hit::Config => {
                click = creative;
                self.cfg.cheat ^= click;
                self.dirty |= click;
            }
            Hit::MarkButton => (self.cfg.marks, self.dirty) = (!self.cfg.marks, true),
            Hit::HistoryButton => (self.cfg.history, self.dirty) = (!self.cfg.history, true),
            Hit::Page(w, d) => self.grids[w as usize].turn(d),
            Hit::Arrow => {
                let l = self.arrow.take().map_or(vec![], |a| a.1);
                self.show_view(self.recipes.clone().and_then(|t| View::all(t, &l)));
                click = false;
            }
            Hit::First(i) => {
                (self.cfg.first[i], self.dirty) = (!self.cfg.first[i], true);
                if let Some(v) = &mut self.view {
                    v.resort();
                }
            }
            Hit::Title => {
                let v = self.view.as_ref().and_then(View::everything);
                self.show_view(v);
                click = false;
            }
            Hit::Put(i) => match self.view.as_ref().and_then(|v| v.place(i)) {
                Some(p) => {
                    use modapi::client::recipe_view::Place;
                    match p {
                        Place::Recipe(r) => cx.actions.place_recipe(r, shift),
                        Place::WorldRecipe(i) => {
                            if let Some(table) = &self.recipes {
                                cx.actions.place_world_recipe(&table.world, i, shift);
                            }
                        }
                        Place::Fuel(item) => cx.actions.add_fuel(item, shift),
                    }
                    self.close();
                }
                None => click = false,
            },
            Hit::Mark(i) => {
                if let Some((c, e)) = self.view.as_ref().and_then(|v| v.entry(i)) {
                    self.mark_recipe(c, e);
                }
            }
            _ => click = self.view.as_mut().is_some_and(|v| v.act(h)),
        }
        if click {
            self.click();
        }
    }

    /// R 怎么做、U 能做什么、A 收藏、Ctrl+O 隐藏、Ctrl+F 搜索。
    fn hotkey(&mut self, key: i32, v: &ContainerView) -> bool {
        match key {
            KEY_O if v.ctrl => {
                (self.cfg.show, self.dirty) = (!self.cfg.show, true);
                return true;
            }
            KEY_F if v.ctrl && self.cfg.show && self.bar.w > 0.0 => {
                self.typing = true;
                self.search.focus();
                return true;
            }
            KEY_R | KEY_U | KEY_A if !v.ctrl => {}
            _ => return false,
        }
        let mine = self.hit(v.mouse).and_then(|h| self.stack_of(h));
        let Some((s, recipe)) = mine.or(v.under.clone().filter(|_| !self.open()).map(|s| (s, None))) else { return false };
        match (key, recipe) {
            (KEY_R, _) => self.look(s, Role::Out, recipe),
            (KEY_U, _) => self.look(s, Role::In, None),
            (_, Some((c, e))) => self.mark_recipe(c, e),
            _ => self.toggle_mark(full_name(s.id), Stack::new(s.id, 1), None),
        }
        true
    }

    fn lines(&self, g: &mut dyn GuiGraphics, h: Hit, creative: bool) -> Vec<(String, u32)> {
        let t = |g: &mut dyn GuiGraphics, k: &str, c: u32| (g.translate(k, &[]), c);
        match h {
            Hit::Config => {
                let mut l = vec![("JEI".to_string(), WHITE)];
                if !self.cfg.show {
                    l.push(t(g, "jei.hidden", GOLD));
                }
                l.extend((1..=4).map(|k| t(g, &format!("jei.help.{k}"), GRAY)));
                l.push(match (creative, self.cfg.cheat) {
                    (false, _) => t(g, "jei.cheat.no", GRAY),
                    (_, true) => t(g, "jei.cheat.on", RED),
                    _ => t(g, "jei.cheat.off", GOLD),
                });
                l
            }
            Hit::MarkButton => vec![t(g, if self.cfg.marks { "jei.marks.on" } else { "jei.marks.off" }, WHITE), t(g, "jei.marks.use", GRAY)],
            Hit::HistoryButton => vec![t(g, if self.cfg.history { "jei.history.on" } else { "jei.history.off" }, WHITE)],
            Hit::Arrow => vec![t(g, "jei.show", WHITE)],
            h => self.view.as_ref().map_or(vec![], |v| v.tooltip(g, h, &|c, e| marked(&self.marks, c, e), self.cfg.first)),
        }
    }
}

impl ContainerOverlay for Jei {
    fn layout(&mut self, g: &mut dyn GuiGraphics, v: &ContainerView, src: &dyn RecipeSource) {
        self.arrow = v.click_area.as_ref().map(|([x, y, w, h], l)| (R::new(*x, *y, *w, *h), l.clone()));
        self.refresh(g, src);
        if let Some((id, role)) = self.ask.take() {
            self.look(Stack::new(id, 1), role, None);
        }
        let (w, h) = (g.gui_width() as f32, g.gui_height() as f32);
        let (mut left, mut right) = (v.left, v.right);
        if let Some(w) = &mut self.view {
            w.layout(g, v.station, &v.stock, src, &|c, e| marked(&self.marks, c, e), self.cfg.first);
            (left, right) = (w.left(), w.area.right());
        }
        // IngredientListOverlayLayout：右边，搜索框在最下面
        self.grids[0].place(R::new(right, 0.0, w - right, h - 22.0), true, self.found.len(), 16);
        let l = &self.grids[0];
        let (x, bw) = if l.rows > 0 { (l.area.x, l.area.w) } else { (right + 6.0, w - right - 12.0) };
        self.config = if bw >= 20.0 { R::new(x + bw - 20.0, h - 26.0, 20.0, 20.0) } else { R::default() };
        self.bar = if l.rows > 0 { R::new(x, h - 26.0, bw - 20.0, 20.0) } else { R::default() };
        // BookmarkOverlayLayout：左边，两个按钮在最下面；查询历史（两行）在书签下面
        let mut bottom = h - 22.0;
        let n = if self.cfg.history { self.history.len() } else { 0 };
        let hist = &mut self.grids[2];
        hist.place(if n > 0 { R::new(0.0, h - 96.0, left, 70.0) } else { R::default() }, false, n, 2);
        if hist.rows > 0 {
            bottom = h - 96.0;
        }
        self.grids[1].place(R::new(0.0, 0.0, left, bottom), false, self.marks.len(), 16);
        self.buttons = if left >= 54.0 { [R::new(6.0, h - 26.0, 20.0, 20.0), R::new(28.0, h - 26.0, 20.0, 20.0)] } else { [R::default(); 2] };
    }

    /// 列表、书签、搜索框；配方窗口开着就一起画。
    fn render(&mut self, g: &mut dyn GuiGraphics, v: &ContainerView) {
        let look = Look { hover: self.hit(v.mouse), held: self.press.map(|p| p.0) };
        if let Some(w) = &self.view {
            w.draw(g, &look, self.start.elapsed(), &|c, e| marked(&self.marks, c, e), self.cfg.first);
        }
        for w in GRIDS.into_iter().filter(|&w| self.visible(w)) {
            let l = &self.grids[w as usize];
            let (a, b) = (l.prev(), l.next());
            fill(g, a.right(), a.y, b.x, a.bottom(), BAR);
            center(g, &format!("{}/{}", l.first / l.per() + 1, l.pages()), l.nav, l.nav.w - 40.0);
            look.button(g, a, Hit::Page(w, -1), "arrow_previous", l.pages() > 1, false);
            look.button(g, b, Hit::Page(w, 1), "arrow_next", l.pages() > 1, false);
            for (r, i) in l.shown() {
                let h = Hit::Item(w, i);
                let Some((s, recipe)) = self.stack_of(h) else { continue };
                item(g, Stack { count: 1, ..s }, r.x + 1.0, r.y + 1.0, look.hover == Some(h));
                if let Some((c, _)) = recipe
                    && let Some(cat) = self.recipes.as_ref().and_then(|t| t.categories.get(c))
                {
                    // 收藏的是配方：右下角画上是哪一类
                    g.push_pose();
                    g.pose_translate(r.x + 9.0, r.y + 9.0);
                    g.pose_scale(0.5, 0.5);
                    g.item(&Stack { count: 1, ..cat.icon.clone() }, 0, 0);
                    g.pop_pose();
                }
            }
        }
        if self.cfg.show && self.bar.w > 0.0 {
            nine(g, "search_background", self.bar, 6.0);
            self.search.render_bare(g, [self.bar.x, self.bar.y, self.bar.w, self.bar.h].map(|v| v as i32), self.typing, "");
        }
        look.button(g, self.config, Hit::Config, if self.cheating(v.creative) { "config_button_cheat" } else { "config_button" }, true, false);
        let (a, b) = (self.cfg.show && self.cfg.marks, self.cfg.show && self.cfg.history);
        look.button(g, self.buttons[0], Hit::MarkButton, if a { "bookmark_button_enabled" } else { "bookmark_button_disabled" }, true, a);
        look.button(g, self.buttons[1], Hit::HistoryButton, if b { "history_button_enabled" } else { "history_button_disabled" }, true, b);
    }

    fn render_tooltip(&mut self, g: &mut dyn GuiGraphics, v: &ContainerView) {
        let Some(h) = self.hit(v.mouse) else { return };
        let (x, y) = (v.mouse.0 as i32, v.mouse.1 as i32);
        if v.carried.is_some() && !self.open() {
            if self.cheating(v.creative) && matches!(h, Hit::Item(..) | Hit::Blank) {
                let l = [(g.translate("jei.delete", &[]), WHITE)];
                g.tooltip(&l, x, y);
            }
            return;
        }
        if let Some((s, _)) = self.stack_of(h) {
            g.item_tooltip(&s, x, y);
            return;
        }
        let lines = self.lines(g, h, v.creative);
        if !lines.is_empty() {
            g.tooltip(&lines, x, y);
        }
    }

    fn covers_screen(&self) -> bool {
        self.open()
    }

    fn mouse_pressed(&mut self, button: i32, cx: &mut OverlayCtx) -> bool {
        let m = cx.view.mouse;
        let hit = self.hit(m);
        self.typing = hit == Some(Hit::Search);
        if self.typing {
            if button == MOUSE_RIGHT {
                self.search = EditBox::new("", 128);
            }
            self.search.focus();
            self.search.click(cx.font_width, (m.0 - self.bar.x) as f64);
        }
        self.press = hit.map(|h| (h, button));
        hit.is_some()
    }

    fn mouse_released(&mut self, button: i32, cx: &mut OverlayCtx) -> bool {
        let Some((h, b)) = self.press.take() else { return self.open() };
        if b == button && self.hit(cx.view.mouse) == Some(h) {
            self.act(h, b, cx);
        }
        true
    }

    fn mouse_scrolled(&mut self, dy: f64, cx: &mut OverlayCtx) -> bool {
        let m = cx.view.mouse;
        let dir = if dy < 0.0 { 1 } else { -1 };
        for w in GRIDS {
            let g = &self.grids[w as usize];
            if self.visible(w) && (g.area.has(m) || g.nav.has(m)) {
                if dy != 0.0 {
                    self.grids[w as usize].turn(dir);
                }
                return true;
            }
        }
        if let Some(v) = self.view.as_mut().filter(|_| dy != 0.0) {
            v.wheel(m, dir);
        }
        self.open()
    }

    fn key_pressed(&mut self, k: &KeyInput, text: Option<&str>, inventory: bool, cx: &mut OverlayCtx) -> bool {
        if self.typing {
            if matches!(k.key, ESCAPE | ENTER | NUMPAD_ENTER) {
                self.typing = false;
                return true;
            }
            let mut sc = ScreenCtx { width: 0, height: 0, widgets: &mut Vec::new(), font_width: cx.font_width, screens: &self.screens, inventory_key: None, clipboard: cx.clipboard };
            if !self.search.key_pressed(k, &mut sc)
                && !k.mods.ctrl
                && let Some(t) = text
            {
                self.search.insert_text(t);
            }
            return true;
        }
        if !self.open() {
            // 界面自己在打字：只认带 Ctrl 的
            return (!cx.view.typing || cx.view.ctrl) && self.hotkey(k.key, cx.view);
        }
        match k.key {
            ESCAPE => self.close(),
            _ if inventory => self.close(),
            BACKSPACE => self.view = self.back.pop(),
            PAGE_UP | PAGE_DOWN => {
                let d = if k.key == PAGE_UP { -1 } else { 1 };
                if let Some(v) = &mut self.view {
                    v.act(if cx.view.shift { Hit::Category(d) } else { Hit::RecipePage(d) });
                }
            }
            _ => drop(self.hotkey(k.key, cx.view)),
        }
        true
    }

    fn text_input(&mut self, text: &str, done: bool) -> bool {
        if self.typing {
            if done { self.search.insert_text(text) } else { self.search.preedit = text.into() }
        }
        self.typing || self.open()
    }

    fn text_field(&self) -> Option<[f32; 4]> {
        self.typing.then_some([self.bar.x, self.bar.y, self.bar.w, self.bar.h])
    }

    fn removed(&mut self) {
        self.close();
        self.names.clear();
        if std::mem::take(&mut self.dirty)
            && let Some(d) = self.dir.lock().unwrap_or_else(|e| e.into_inner()).as_deref()
        {
            self.cfg.save(d);
        }
    }

    /// `=搜索词`、`:out:物品`（怎么做）、`:in:物品`（能做什么）；先把历史打开、收藏火把。只改内存里的，不写文件。
    fn show(&mut self, what: &str) {
        (self.cfg, self.cfg_read) = (Config { history: true, list: vec!["minecraft:torch".into()], ..Default::default() }, true);
        self.marks_read = false;
        if let Some(q) = what.strip_prefix('=') {
            self.search.insert_text(q);
        }
        for (p, role) in [(":out:", Role::Out), (":in:", Role::In)] {
            if let Some(s) = what.strip_prefix(p).and_then(|n| Stack::named(n, 1)) {
                self.ask = Some((s.id, role));
            }
        }
    }
}

/// 鼠标停在哪、按着哪个：按钮样子看它。
pub struct Look {
    pub hover: Option<Hit>,
    pub held: Option<Hit>,
}

impl Look {
    /// 一个按钮（IconButton）：底图按状态换，图标居中，按着的时候往右下挪半像素。
    pub fn button(&self, g: &mut dyn GuiGraphics, r: R, h: Hit, icon: &str, active: bool, down: bool) {
        if r.w <= 0.0 {
            return;
        }
        let over = active && self.hover == Some(h);
        let down = down || over && self.held == Some(h);
        let bg = match (down, over) {
            (true, true) => "button_pressed_highlight",
            (true, _) => "button_pressed",
            _ if !active => "button_disabled",
            (_, true) => "button_highlight",
            _ => "button_enabled",
        };
        nine(g, bg, r, 6.0);
        let d = if down { 0.5 } else { 0.0 };
        let (w, h) = sprite_size(icon);
        sprite(g, icon, r.x + (r.w - w as f32) / 2.0 + d, r.y + (r.h - h as f32) / 2.0 + d);
    }
}

pub fn fill(g: &mut dyn GuiGraphics, x0: f32, y0: f32, x1: f32, y1: f32, c: u32) {
    g.fill(x0 as i32, y0 as i32, x1 as i32, y1 as i32, c);
}

pub fn nine(g: &mut dyn GuiGraphics, name: &str, r: R, border: f32) {
    g.blit_nine_sliced(&format!("jei:{name}"), r.x as i32, r.y as i32, r.w as i32, r.h as i32, border, WHITE);
}

/// 照原来大小画一张，位置可以是半个像素。
pub fn sprite(g: &mut dyn GuiGraphics, name: &str, x: f32, y: f32) {
    let (w, h) = sprite_size(name);
    g.push_pose();
    g.pose_translate(x, y);
    g.blit_sprite(&format!("jei:{name}"), 0, 0, w, h, WHITE);
    g.pop_pose();
}

/// 精灵的一块：从 (u, v) 起 w×h，画在 (x, y)。
pub fn part(g: &mut dyn GuiGraphics, name: &str, x: f32, y: f32, [u, v, w, h]: [f32; 4]) {
    let (tw, th) = sprite_size(name);
    g.blit(&format!("jei:textures/gui/sprites/{name}.png"), x as i32, y as i32, u, v, w as i32, h as i32, tw, th, WHITE);
}

/// 一格物品；鼠标停着就加亮。
pub fn item(g: &mut dyn GuiGraphics, s: Stack, x: f32, y: f32, on: bool) {
    let (x, y) = (x as i32, y as i32);
    if on {
        g.blit_sprite("minecraft:container/slot_highlight_back", x - 4, y - 4, 24, 24, WHITE);
    }
    g.item(&s, x, y);
    if on {
        g.blit_sprite("minecraft:container/slot_highlight_front", x - 4, y - 4, 24, 24, WHITE);
    }
}

/// 白字带阴影，居中；太长就截掉加省略号。
pub fn center(g: &mut dyn GuiGraphics, s: &str, r: R, max: f32) {
    let mut n = s.chars().count();
    let mut t = s.to_string();
    let mut w = g.text_width(&t) as f32;
    while w > max && n > 1 {
        n -= 1;
        t = s.chars().take(n).chain("...".chars()).collect();
        w = g.text_width(&t) as f32;
    }
    g.text(&t, (r.x + ((r.w - w) / 2.0).round()) as i32, (r.y + ((r.h - 9.0) / 2.0).round()) as i32, WHITE, true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;
    use crate::recipes;
    use modapi::client::key::Mods;
    use modapi::client::overlay::Station;
    use modapi::{BookRecipe, Slot};
    use modtest::client::Recorded;

    /// 记下让容器界面做的事。
    #[derive(Default)]
    struct Did {
        placed: Vec<(Stack, bool)>,
        carried: Slot,
    }
    impl modapi::client::overlay::ContainerActions for Did {
        fn place_recipe(&mut self, r: &'static BookRecipe, max: bool) {
            self.placed.push((r.out.clone(), max));
        }
        fn place_world_recipe(&mut self, _: &modapi::WorldRules, _: u32, _: bool) {
            panic!("默认表应走原有的摆放入口");
        }
        fn add_fuel(&mut self, _: BlockId, _: bool) {}
        fn set_creative_carried(&mut self, s: Slot) {
            self.carried = s;
        }
    }

    struct Bench {
        j: Jei,
        g: Recorded,
        v: ContainerView,
        did: Did,
        screens: Screens,
    }

    impl Bench {
        /// 480×270 的生存物品栏，手上有 9 块橡木木板，设置存在 `dir`。
        fn new(dir: Option<std::path::PathBuf>) -> Self {
            let screens = Screens::default();
            let j = Jei::new(std::sync::Arc::new(std::sync::Mutex::new(dir)), screens.clone());
            let v = ContainerView { left: 152.0, right: 328.0, mouse: (240.0, 200.0), station: Station::Craft(2), stock: vec![Stack::named("oak_planks", 9)], ..Default::default() };
            let mut b = Self { j, g: Recorded::new(480, 270), v, did: Did::default(), screens };
            b.frame();
            b
        }
        fn frame(&mut self) {
            self.j.layout(&mut self.g, &self.v, &Fake);
        }
        fn with<T>(&mut self, f: impl FnOnce(&mut Jei, &mut OverlayCtx) -> T) -> T {
            f(&mut self.j, &mut OverlayCtx { view: &self.v, actions: &mut self.did, font_width: &mut |s| 6 * s.chars().count() as i32, clipboard: &mut || None })
        }
        fn click(&mut self, at: (f32, f32), button: i32) {
            self.v.mouse = at;
            assert!(self.with(|j, cx| j.mouse_pressed(button, cx)), "{at:?} 应归配方查看");
            assert!(self.with(|j, cx| j.mouse_released(button, cx)));
            self.v.carried = self.did.carried.clone();
            self.frame();
        }
        fn key(&mut self, key: i32, inventory: bool) -> bool {
            let k = KeyInput { key, mods: Mods { shift: self.v.shift, ctrl: self.v.ctrl, alt: false }, repeat: false };
            let used = self.with(|j, cx| j.key_pressed(&k, None, inventory, cx));
            self.frame();
            used
        }
        fn find(&self, h: Hit) -> (f32, f32) {
            (0..270).flat_map(|y| (0..480).map(move |x| (x as f32, y as f32))).find(|&m| self.j.hit(m) == Some(h)).unwrap_or_else(|| panic!("界面上找不到 {h:?}"))
        }
        /// 列表第一格的中间。
        fn first(&self) -> (f32, f32) {
            let r = self.j.grids[0].shown().next().expect("列表是空的").0;
            (r.x + 9.0, r.y + 9.0)
        }
    }

    // jei / 物品列表和搜索、配方窗口、书签和查询历史、作弊模式
    #[test]
    fn click_through() {
        recipes::init(&Fake);
        let mut b = Bench::new(None);
        // 界面自己的地方不归它
        assert!(!b.with(|j, cx| j.mouse_pressed(MOUSE_LEFT, cx)));
        // 搜出工作台，左键看怎么做，按 + 摆好
        b.j.search.insert_text("crafting_table");
        b.frame();
        assert_eq!(b.j.found.len(), 1);
        let first = b.first();
        b.click(first, MOUSE_LEFT);
        assert!(b.j.covers_screen() && b.j.view.as_ref().unwrap().place(0).is_some());
        assert!(b.screens.take_sounds() > 0, "点了有声音");
        let put = b.find(Hit::Put(0));
        b.click(put, MOUSE_LEFT);
        assert!(!b.j.covers_screen());
        assert_eq!(b.did.placed.iter().map(|p| (p.0.name(), p.1)).collect::<Vec<_>>(), [("crafting_table", false)]);
        // 背包里悬停按 U 看用途，按 A 收藏，退格回去
        (b.v.mouse, b.v.under) = ((240.0, 200.0), Stack::named("oak_planks", 5));
        assert!(b.key(KEY_U, false) && b.j.covers_screen());
        let mark = b.find(Hit::Mark(0));
        b.click(mark, MOUSE_LEFT);
        assert!(b.j.cfg.list.len() == 1 && b.j.marks[0].recipe == recipes::find(&b.j.cfg.list[0]) && b.j.dirty);
        assert!(b.key(BACKSPACE, false) && !b.j.covers_screen());
        (b.v.mouse, b.v.under) = ((240.0, 200.0), None);
        assert!(!b.key(8, true)); // 没开着就让物品栏自己关
        // 作弊：点一下拿一个，再点一下两个，点别的删掉
        (b.v.creative, b.j.cfg.cheat) = (true, true);
        b.click(first, MOUSE_LEFT);
        b.click(first, MOUSE_LEFT);
        assert_eq!(b.did.carried.clone().map(|s| (s.name(), s.count)), Some(("crafting_table", 2)));
        b.j.search = EditBox::new("", 128);
        b.frame();
        let first = b.first();
        b.click(first, MOUSE_LEFT);
        assert!(b.did.carried.is_none());
    }

    // jei / 开关和书签存在配置目录 / 关界面时存，下次读回来
    #[test]
    fn settings_are_kept() {
        let dir = std::env::temp_dir().join(format!("rmc-test-jei-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut b = Bench::new(Some(dir.clone()));
        b.v.under = Stack::named("oak_planks", 1);
        assert!(b.key(KEY_A, false));
        b.v.ctrl = true;
        assert!(b.key(KEY_O, false));
        b.j.removed();
        let mut b = Bench::new(Some(dir.clone()));
        let c = Config { show: false, list: vec!["minecraft:oak_planks".into()], ..Default::default() };
        assert_eq!(b.j.cfg, c);
        assert_eq!(b.j.marks.len(), 1);
        // 没改过就不写
        std::fs::remove_file(dir.join("jei.json")).unwrap();
        b.j.removed();
        assert!(!dir.join("jei.json").exists());
        // 写坏的改名留着，用默认的
        std::fs::write(dir.join("jei.json"), "{").unwrap();
        assert_eq!(Bench::new(Some(dir.clone())).j.cfg, Config::default());
        assert!(dir.join("jei.json.damaged").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn grid_layout() {
        // 生存物品栏，427×240：右边 126 宽，6 列 10 行（和 JEI 自己的测试一样）
        let mut g = Grid::default();
        g.place(R::new(301.0, 0.0, 126.0, 218.0), true, 1000, 16);
        assert_eq!((g.area, g.nav), (R::new(313.0, 28.0, 108.0, 180.0), R::new(313.0, 6.0, 108.0, 20.0)));
        assert_eq!((g.per(), g.pages()), (60, 17));
        g.turn(-1);
        assert_eq!((g.first, g.shown().count()), (960, 40));
        g.turn(1);
        assert_eq!(g.first, 0);
        g.place(R::new(301.0, 0.0, 126.0, 218.0), true, 13, 16);
        assert_eq!((g.rows, g.shown().count(), g.at((314.0, 29.0)), g.at((420.0, 81.0))), (3, 13, Some(0), None));
        g.place(R::new(301.0, 0.0, 40.0, 218.0), true, 13, 16);
        assert_eq!((g.rows, g.shown().count()), (0, 0));
    }
}
