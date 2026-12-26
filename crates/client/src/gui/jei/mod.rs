//! JEI（Just Enough Items，MIT，见 mods/jei/LICENSE-JEI.txt）：右边的物品列表、搜索框，左边的书签和查询历史，
//! 配方窗口在 view.rs。外观、尺寸、操作照 JEI，逻辑按我们自己的界面写。
//! 排版每帧重算（很便宜），输入用上一帧排好的位置；搜索结果、能不能做只在变了的时候算。

pub mod recipes;
mod search;
mod view;

use std::collections::HashMap;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use winit::keyboard::KeyCode;
use world::BlockId;
use world::blocks::reg;

use super::Gui;
use super::canvas::Canvas;
use super::menu::edit::{Edit, Reply};
use super::screen::{Screen, Station, Tab, stack_lines, tooltip};
use crate::inventory::{Inventory, Slot, Stack};
use ::game::menu::{Port, UiAct};
use recipes::{Place, Role, table};
use search::{Name, Query};
use view::View;

const WHITE: u32 = 0xFFFF_FFFF;
const GRAY: u32 = 0xFFAA_AAAA;
const GOLD: u32 = 0xFFFF_AA00;
const RED: u32 = 0xFFFF_5555;
/// 翻页条的底色。
const BAR: u32 = 0x3000_0000;

macro_rules! sprites {
    ($($n:literal)*) => { &[$(($n, include_bytes!(concat!("../../../../../mods/jei/assets/jei/textures/gui/sprites/", $n, ".png")))),*] };
}

const SPRITES: &[(&str, &[u8])] = sprites! {
    "slot" "output_slot" "tab_selected" "tab_unselected" "recipe_arrow" "recipe_arrow_filled" "recipe_plus_sign"
    "button_disabled" "button_enabled" "button_highlight" "button_pressed" "button_pressed_highlight"
    "catalyst_tab" "recipe_options_tab" "gui_background" "recipe_catalyst_slot_background" "search_background" "single_recipe_background"
    "arrow_next" "arrow_previous" "bookmarks_first" "craftable_first" "config_button" "config_button_cheat"
    "bookmark_button_disabled" "bookmark_button_enabled" "history_button_disabled" "history_button_enabled"
    "flame" "flame_empty" "list_badge" "recipe_bookmark" "recipe_transfer" "shapeless_icon"
};

/// 自带的图（Gui::tex 里名字以 jei/ 开头的）。
pub fn png(name: &str) -> Option<assets::Rgba> {
    let (_, b) = SPRITES.iter().find(|s| s.0 == name)?;
    assets::decode_png(b).ok()
}

/// 自带的文字。
pub fn lang(zh: bool) -> &'static str {
    if zh { include_str!("../../../../../mods/jei/assets/jei/lang/zh_cn.json") } else { include_str!("../../../../../mods/jei/assets/jei/lang/en_us.json") }
}

/// 记在 options.json 里的。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub show: bool,
    pub cheat: bool,
    pub marks: bool,
    pub history: bool,
    /// 书签配方优先、能做的优先。
    pub first: [bool; 2],
    /// 书签：物品名，或者“页/配方”。
    pub list: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self { show: true, cheat: false, marks: true, history: false, first: [true; 2], list: Vec::new() }
    }
}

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
enum Which {
    List,
    Marks,
    History,
}

/// 点到的是什么。按下和松开在同一个东西上才算。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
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

pub enum Do {
    Click,
    Place(Place, bool),
    Copy(String),
}

/// 输入那一刻的情况。
pub struct Ctx {
    pub mouse: (f32, f32),
    pub shift: bool,
    pub ctrl: bool,
    /// 鼠标下面界面里那一格的东西。
    pub under: Slot,
    /// 界面自己正在打字。
    pub typing: bool,
}

struct Mark {
    name: String,
    stack: Stack,
    recipe: Option<(usize, usize)>,
}

pub struct Jei {
    pub cfg: Config,
    /// cfg 改过，关界面时存。
    pub dirty: bool,
    /// 玩家在创造模式。
    pub creative: bool,
    pub out: Vec<Do>,
    items: Vec<BlockId>,
    names: Vec<Name>,
    /// 搜索结果（items 的下标）和它是按哪个词算的。
    found: Vec<usize>,
    found_for: Option<String>,
    search: Edit,
    typing: bool,
    grids: [Grid; 3],
    marks: Vec<Mark>,
    marks_read: bool,
    history: Vec<Stack>,
    bar: R,
    config: R,
    buttons: [R; 2],
    press: Option<(Hit, u8)>,
    view: Option<View>,
    back: Vec<View>,
    arrow: Option<(R, Vec<&'static str>)>,
    station: Station,
    start: Instant,
}

const GRIDS: [Which; 3] = [Which::List, Which::Marks, Which::History];

fn marked(marks: &[Mark], c: usize, e: usize) -> bool {
    marks.iter().any(|m| m.recipe == Some((c, e)))
}

impl Jei {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            dirty: false,
            creative: false,
            out: Vec::new(),
            items: Vec::new(),
            names: Vec::new(),
            found: Vec::new(),
            found_for: None,
            search: Edit::new("", 128),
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
            station: Station::None,
            start: Instant::now(),
        }
    }

    /// 截图检查用：=搜索词、:out:物品、:in:物品。
    pub fn test(&mut self, what: &str) {
        if let Some(q) = what.strip_prefix('=') {
            self.search.insert(q);
        }
        for (p, role) in [(":out:", Role::Out), (":in:", Role::In)] {
            if let Some(s) = what.strip_prefix(p).and_then(|n| Stack::named(n, 1)) {
                self.look(s, role, None);
            }
        }
    }

    /// 换了语言：名字重新取。
    pub fn forget_names(&mut self) {
        self.names.clear();
        self.found_for = None;
    }

    /// 回到原来的界面；界面关了也叫它。
    pub fn close(&mut self) {
        (self.view, self.press, self.typing) = (None, None, false);
        self.back.clear();
    }

    /// 配方窗口开着（盖住原来的界面）。
    pub fn open(&self) -> bool {
        self.view.is_some()
    }

    /// 正在往搜索框打字：框在哪。
    pub fn field(&self) -> Option<[f32; 4]> {
        self.typing.then_some([self.bar.x, self.bar.y, self.bar.w, self.bar.h])
    }

    /// 点物品是直接拿，不是看配方。
    fn cheating(&self) -> bool {
        self.cfg.cheat && self.creative
    }

    // ---------------- 排版 ----------------

    pub fn layout(&mut self, gui: &mut Gui, sc: &Screen, inv: &Inventory) {
        self.station = sc.station();
        self.arrow = sc.arrow().map(|([x, y, w, h], l)| (R::new(x, y, w, h), l));
        self.refresh(gui);
        let (w, h) = gui.size;
        let (mut left, mut right) = sc.bounds();
        if let Some(v) = &mut self.view {
            v.layout(gui, self.station, &sc.stock(inv), &|c, e| marked(&self.marks, c, e), self.cfg.first);
            (left, right) = (v.left(), v.area.right());
        }
        // IngredientListOverlayLayout：右边，搜索框在最下面
        self.grids[0].place(R::new(right, 0.0, w - right, h - 22.0), true, self.found.len(), 16);
        let g = &self.grids[0];
        let (x, bw) = if g.rows > 0 { (g.area.x, g.area.w) } else { (right + 6.0, w - right - 12.0) };
        self.config = if bw >= 20.0 { R::new(x + bw - 20.0, h - 26.0, 20.0, 20.0) } else { R::default() };
        self.bar = if g.rows > 0 { R::new(x, h - 26.0, bw - 20.0, 20.0) } else { R::default() };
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

    /// 名字表（第一次打开时建）、书签、搜索结果。
    fn refresh(&mut self, gui: &Gui) {
        if self.names.is_empty() {
            self.items = Tab::Search.items();
            let mut tags: HashMap<BlockId, Vec<&'static str>> = HashMap::new();
            for (t, l) in sim::rules::rules().tags() {
                l.iter().for_each(|&i| tags.entry(i).or_default().push(t));
            }
            let name = |&id: &BlockId| {
                let mut tags = tags.remove(&id).unwrap_or_default();
                if reg().as_block(id).is_some() {
                    tags.extend(reg().tag_names(id));
                }
                Name { local: gui.item_name(id).to_lowercase(), id: sim::item::name(id), tags }
            };
            self.names = self.items.iter().map(name).collect();
        }
        if !self.marks_read {
            self.marks_read = true;
            let read = |n: &String| {
                let recipe = if n.contains('/') { Some(recipes::find(n)?) } else { None };
                let stack = match recipe {
                    Some((c, e)) => table()[c].list[e].out()?,
                    None => Stack::named(n, 1)?,
                };
                Some(Mark { name: n.clone(), stack, recipe })
            };
            self.marks = self.cfg.list.iter().filter_map(read).collect();
        }
        let text = self.search.text();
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
            Hit::Item(Which::Marks, i) => self.marks.get(i).map(|m| (m.stack, m.recipe)),
            Hit::Item(Which::History, i) => self.history.get(i).copied().map(plain),
            Hit::Slot(..) | Hit::Station(_) => self.view.as_ref()?.stack(h, self.start.elapsed()).map(plain),
            _ => None,
        }
    }

    // ---------------- 查配方 ----------------

    fn show(&mut self, v: Option<View>) -> bool {
        let Some(v) = v else { return false };
        if let Some(old) = self.view.replace(v) {
            self.back.push(old);
        }
        self.out.push(Do::Click);
        true
    }

    /// 怎么做（Out）/ 能做什么（In）。收藏的配方直接翻到那一条。
    fn look(&mut self, s: Stack, role: Role, recipe: Option<(usize, usize)>) {
        if !self.show(View::of(s.id, role)) {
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
            Some(i) => drop(self.marks.remove(i)),
            None => self.marks.push(Mark { name, stack, recipe }),
        }
        self.cfg.list = self.marks.iter().map(|m| m.name.clone()).collect();
        self.dirty = true;
        if let Some(v) = &mut self.view {
            v.resort();
        }
    }

    fn mark_recipe(&mut self, c: usize, e: usize) {
        let entry = &table()[c].list[e];
        if let Some(s) = entry.out() {
            self.toggle_mark(entry.key(table()[c].uid), s, Some((c, e)));
        }
    }

    // ---------------- 输入 ----------------

    /// 按下鼠标。返回 true = 归 JEI 管。
    pub fn mouse_down(&mut self, gui: &mut Gui, c: &Ctx, button: u8) -> bool {
        let hit = self.hit(c.mouse);
        self.typing = hit == Some(Hit::Search);
        if self.typing {
            if button == 1 {
                self.search = Edit::new("", 128);
            }
            self.search.focus();
            self.search.click(gui, c.mouse.0 - self.bar.x - 4.0, c.shift);
        }
        self.press = hit.map(|h| (h, button));
        hit.is_some()
    }

    pub fn mouse_up(&mut self, p: &mut Port, c: &Ctx, button: u8) -> bool {
        let Some((h, b)) = self.press.take() else { return self.open() };
        if b == button && self.hit(c.mouse) == Some(h) {
            self.act(p, h, b, c);
        }
        true
    }

    fn act(&mut self, p: &mut Port, h: Hit, button: u8, c: &Ctx) {
        let panel = matches!(h, Hit::Item(..) | Hit::Blank) && !self.open();
        if self.cheating() && panel && p.inv().carried.is_some_and(|a| self.stack_of(h).is_none_or(|(b, _)| !a.same(&b))) {
            p.ui(UiAct::CreativeCarried(None)); // 点在列表上 = 删掉手上的
            return;
        }
        if let Some((s, recipe)) = self.stack_of(h) {
            if self.cheating() && recipe.is_none() && matches!(h, Hit::Item(..)) {
                let full = button == 2 || button == 0 && c.shift;
                let n = p.inv().carried.map_or(0, |c| c.count);
                p.ui(UiAct::CreativeCarried(s.with(if full { s.max() } else { (n + 1).min(s.max()) })));
                return;
            }
            match button {
                0 => self.look(s, Role::Out, recipe),
                1 => self.look(s, Role::In, None),
                _ => {}
            }
            return;
        }
        if button != 0 {
            return;
        }
        let mut click = true;
        match h {
            Hit::Config => {
                click = self.creative;
                self.cfg.cheat ^= click;
                self.dirty |= click;
            }
            Hit::MarkButton => (self.cfg.marks, self.dirty) = (!self.cfg.marks, true),
            Hit::HistoryButton => (self.cfg.history, self.dirty) = (!self.cfg.history, true),
            Hit::Page(w, d) => self.grids[w as usize].turn(d),
            Hit::Arrow => {
                let l = self.arrow.take().map_or(vec![], |a| a.1);
                self.show(View::all(&l));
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
                self.show(v);
                click = false;
            }
            Hit::Put(i) => match self.view.as_ref().and_then(|v| v.place(i)) {
                Some(p) => {
                    self.out.push(Do::Place(p, c.shift));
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
            self.out.push(Do::Click);
        }
    }

    pub fn wheel(&mut self, m: (f32, f32), dy: f32) -> bool {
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

    /// 按键。返回 true = 用掉了。shut = 这是打开 / 关闭物品栏的键。
    pub fn key(&mut self, code: KeyCode, text: Option<&str>, c: &Ctx, shut: bool, paste: &mut dyn FnMut() -> Option<String>) -> bool {
        if self.typing {
            match code {
                KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter => self.typing = false,
                _ => {
                    if let Reply::Copy(t) | Reply::Cut(t) = self.search.key(code, text, c.shift, c.ctrl, paste)
                        && !t.is_empty()
                    {
                        self.out.push(Do::Copy(t));
                    }
                }
            }
            return true;
        }
        if !self.open() {
            // 界面自己在打字：只认带 Ctrl 的
            return (!c.typing || c.ctrl) && self.hotkey(code, c);
        }
        match code {
            KeyCode::Escape => self.close(),
            _ if shut => self.close(),
            KeyCode::Backspace => self.view = self.back.pop(),
            KeyCode::PageUp | KeyCode::PageDown => {
                let d = if code == KeyCode::PageUp { -1 } else { 1 };
                if let Some(v) = &mut self.view {
                    v.act(if c.shift { Hit::Category(d) } else { Hit::RecipePage(d) });
                }
            }
            _ => drop(self.hotkey(code, c)),
        }
        true
    }

    /// R 怎么做、U 能做什么、A 收藏、Ctrl+O 隐藏、Ctrl+F 搜索。
    fn hotkey(&mut self, code: KeyCode, c: &Ctx) -> bool {
        match code {
            KeyCode::KeyO if c.ctrl => {
                (self.cfg.show, self.dirty) = (!self.cfg.show, true);
                return true;
            }
            KeyCode::KeyF if c.ctrl && self.cfg.show && self.bar.w > 0.0 => {
                self.typing = true;
                self.search.focus();
                return true;
            }
            KeyCode::KeyR | KeyCode::KeyU | KeyCode::KeyA if !c.ctrl => {}
            _ => return false,
        }
        let mine = self.hit(c.mouse).and_then(|h| self.stack_of(h));
        let Some((s, recipe)) = mine.or(c.under.filter(|_| !self.open()).map(|s| (s, None))) else { return false };
        match (code, recipe) {
            (KeyCode::KeyR, _) => self.look(s, Role::Out, recipe),
            (KeyCode::KeyU, _) => self.look(s, Role::In, None),
            (_, Some((c, e))) => self.mark_recipe(c, e),
            _ => self.toggle_mark(crate::save::item_name(s.id), Stack::new(s.id, 1), None),
        }
        true
    }

    /// 输入法拼好的字 / 正在拼的字。
    pub fn ime(&mut self, text: &str, done: bool) -> bool {
        if self.typing {
            if done { self.search.insert(text) } else { self.search.preedit = text.into() }
        }
        self.typing || self.open()
    }

    // ---------------- 画 ----------------

    /// 列表、书签、搜索框；配方窗口开着就一起画。
    pub fn draw(&mut self, gui: &mut Gui, cv: &mut Canvas) {
        let look = Look { hover: self.hit(gui.mouse), held: self.press.map(|p| p.0) };
        if let Some(v) = &self.view {
            v.draw(gui, cv, &look, self.start.elapsed(), &|c, e| marked(&self.marks, c, e), self.cfg.first);
        }
        for w in GRIDS.into_iter().filter(|&w| self.visible(w)) {
            let g = &self.grids[w as usize];
            let (a, b) = (g.prev(), g.next());
            cv.fill(a.right(), a.y, b.x, a.bottom(), BAR);
            center(gui, cv, &format!("{}/{}", g.first / g.per() + 1, g.pages()), g.nav, g.nav.w - 40.0);
            look.button(gui, cv, a, Hit::Page(w, -1), "arrow_previous", g.pages() > 1, false);
            look.button(gui, cv, b, Hit::Page(w, 1), "arrow_next", g.pages() > 1, false);
            for (r, i) in g.shown() {
                let h = Hit::Item(w, i);
                let Some((s, recipe)) = self.stack_of(h) else { continue };
                item(gui, cv, Stack { count: 1, ..s }, r.x + 1.0, r.y + 1.0, look.hover == Some(h));
                if let Some((c, _)) = recipe {
                    // 收藏的是配方：右下角画上是哪一类
                    let icon = gui.icons.item(table()[c].icon.id, gui.scale, &mut gui.atlas);
                    cv.blit(icon, r.x + 9.0, r.y + 9.0, 8.0, 8.0);
                }
            }
        }
        if self.cfg.show && self.bar.w > 0.0 {
            nine(gui, cv, "search_background", self.bar, 6.0);
            let r = [self.bar.x, self.bar.y, self.bar.w, self.bar.h];
            self.search.draw_bare(gui, cv, r, self.typing, "");
        }
        look.button(gui, cv, self.config, Hit::Config, if self.cheating() { "config_button_cheat" } else { "config_button" }, true, false);
        let (a, b) = (self.cfg.show && self.cfg.marks, self.cfg.show && self.cfg.history);
        look.button(gui, cv, self.buttons[0], Hit::MarkButton, if a { "bookmark_button_enabled" } else { "bookmark_button_disabled" }, true, a);
        look.button(gui, cv, self.buttons[1], Hit::HistoryButton, if b { "history_button_enabled" } else { "history_button_disabled" }, true, b);
    }

    pub fn tooltip(&self, gui: &mut Gui, cv: &mut Canvas, inv: &Inventory) {
        let m = gui.mouse;
        let Some(h) = self.hit(m) else { return };
        let t = |g: &Gui, k: &str, c: u32| (g.tr(k), c);
        if inv.carried.is_some() && !self.open() {
            if self.cheating() && matches!(h, Hit::Item(..) | Hit::Blank) {
                let l = [t(gui, "jei.delete", WHITE)];
                tooltip(gui, cv, &l, m.0, m.1, false);
            }
            return;
        }
        if let Some((s, _)) = self.stack_of(h) {
            let l = stack_lines(gui, &s);
            tooltip(gui, cv, &l, m.0, m.1, true);
            return;
        }
        let lines = match h {
            Hit::Config => {
                let mut l = vec![("JEI".to_string(), WHITE)];
                if !self.cfg.show {
                    l.push(t(gui, "jei.hidden", GOLD));
                }
                l.extend((1..=4).map(|k| t(gui, &format!("jei.help.{k}"), GRAY)));
                l.push(match (self.creative, self.cfg.cheat) {
                    (false, _) => t(gui, "jei.cheat.no", GRAY),
                    (_, true) => t(gui, "jei.cheat.on", RED),
                    _ => t(gui, "jei.cheat.off", GOLD),
                });
                l
            }
            Hit::MarkButton => vec![t(gui, if self.cfg.marks { "jei.marks.on" } else { "jei.marks.off" }, WHITE), t(gui, "jei.marks.use", GRAY)],
            Hit::HistoryButton => vec![t(gui, if self.cfg.history { "jei.history.on" } else { "jei.history.off" }, WHITE)],
            Hit::Arrow => vec![t(gui, "jei.show", WHITE)],
            h => self.view.as_ref().map_or(vec![], |v| v.tooltip(gui, h, &|c, e| marked(&self.marks, c, e), self.cfg.first)),
        };
        tooltip(gui, cv, &lines, m.0, m.1, true);
    }
}

/// 鼠标停在哪、按着哪个：按钮样子看它。
struct Look {
    hover: Option<Hit>,
    held: Option<Hit>,
}

impl Look {
    /// 一个按钮（IconButton）：底图按状态换，图标居中，按着的时候往右下挪半像素。
    #[allow(clippy::too_many_arguments)]
    fn button(&self, gui: &mut Gui, cv: &mut Canvas, r: R, h: Hit, icon: &str, active: bool, down: bool) {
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
        nine(gui, cv, bg, r, 6.0);
        if let Some(t) = gui.tex(&format!("jei/{icon}")) {
            let d = if down { 0.5 } else { 0.0 };
            let (w, h) = (t.w as f32, t.h as f32);
            cv.blit(t, r.x + (r.w - w) / 2.0 + d, r.y + (r.h - h) / 2.0 + d, w, h);
        }
    }
}

fn nine(gui: &mut Gui, cv: &mut Canvas, name: &str, r: R, border: f32) {
    if let Some(t) = gui.tex(&format!("jei/{name}")) {
        cv.nine_slice(t, r.x, r.y, r.w, r.h, [border.min(r.w / 2.0).min(r.h / 2.0); 4], WHITE, false);
    }
}

fn sprite(gui: &mut Gui, cv: &mut Canvas, name: &str, x: f32, y: f32) {
    if let Some(t) = gui.tex(&format!("jei/{name}")) {
        cv.blit(t, x, y, t.w as f32, t.h as f32);
    }
}

/// 一格物品；鼠标停着就加亮。
fn item(gui: &mut Gui, cv: &mut Canvas, s: Stack, x: f32, y: f32, on: bool) {
    let light = |gui: &mut Gui, cv: &mut Canvas, n: &str| {
        if on && let Some(r) = gui.sprite(n) {
            cv.blit(r, x - 4.0, y - 4.0, 24.0, 24.0);
        }
    };
    light(gui, cv, "container/slot_highlight_back");
    gui.item(cv, s, x, y, 0.0);
    light(gui, cv, "container/slot_highlight_front");
}

/// 白字带阴影，居中；太长就截掉加省略号。返回字占的地方。
fn center(gui: &mut Gui, cv: &mut Canvas, s: &str, r: R, max: f32) {
    let mut n = s.chars().count();
    let mut t = s.to_string();
    let mut w = gui.text_width(&t);
    while w > max && n > 1 {
        n -= 1;
        t = s.chars().take(n).chain("...".chars()).collect();
        w = gui.text_width(&t);
    }
    gui.text(cv, &t, r.x + ((r.w - w) / 2.0).round(), r.y + ((r.h - 9.0) / 2.0).round(), WHITE, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_through() {
        let mut g = Gui::new(None, None, "zh_cn");
        g.size = (480.0, 270.0);
        let mut inv = Inventory::default();
        inv.items[0] = Stack::named("oak_planks", 9);
        let mut sc = Screen::open(false, Tab::Inventory, g.size, &[[false; 2]; 4]);
        let mut j = Jei::new(Config::default());
        let none = &mut || None;
        let ctx = |m: (f32, f32), under: Slot| Ctx { mouse: m, shift: false, ctrl: false, under, typing: false };
        let mid = |r: R| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        macro_rules! click {
            ($m:expr, $b:expr) => {{
                let c = ctx($m, None);
                j.layout(&mut g, &sc, &inv);
                assert!(j.mouse_down(&mut g, &c, $b));
                assert!(crate::testkit::with_mode(j.creative, &mut sc, &mut inv, &mut sim::level::Level::new(1), |_, port| j.mouse_up(port, &c, $b)));
                j.layout(&mut g, &sc, &inv);
            }};
        }
        j.layout(&mut g, &sc, &inv);
        // 界面自己的地方不归 JEI
        assert!(!j.mouse_down(&mut g, &ctx((240.0, 200.0), None), 0));
        // 搜出工作台，左键看怎么做，按 + 摆好
        j.search.insert("crafting_table");
        j.layout(&mut g, &sc, &inv);
        assert_eq!(j.found.len(), 1);
        let first = mid(j.grids[0].shown().next().unwrap().0);
        click!(first, 0);
        assert!(j.open() && j.view.as_ref().unwrap().place(0).is_some());
        let m = (0..270).flat_map(|y| (0..480).map(move |x| (x as f32, y as f32))).find(|&m| j.hit(m) == Some(Hit::Put(0))).unwrap();
        click!(m, 0);
        assert!(!j.open());
        let Some(Do::Place(p, max)) = j.out.drain(..).find(|d| matches!(d, Do::Place(..))) else { panic!() };
        crate::testkit::with_inv(&mut sc, &mut inv, |sc, port| sc.jei_place(port, p, max));
        assert!(inv.craft[..4].iter().all(|s| s.is_some_and(|s| s.count == 1)) && inv.items[0].unwrap().count == 5);
        // 背包里悬停按 U 看用途，按 A 收藏，退格回去
        assert!(j.key(KeyCode::KeyU, None, &ctx((240.0, 200.0), inv.items[0]), false, none));
        assert!(j.open());
        j.layout(&mut g, &sc, &inv);
        let m = (0..270).flat_map(|y| (0..480).map(move |x| (x as f32, y as f32))).find(|&m| j.hit(m) == Some(Hit::Mark(0))).unwrap();
        click!(m, 0);
        assert!(j.cfg.list.len() == 1 && j.marks[0].recipe == recipes::find(&j.cfg.list[0]) && j.dirty);
        assert!(j.key(KeyCode::Backspace, None, &ctx(m, None), false, none) && !j.open());
        assert!(!j.key(KeyCode::KeyE, None, &ctx((240.0, 200.0), None), true, none)); // 没开着就让物品栏自己关
        // 作弊：点一下拿一个，再点一下两个，点别的删掉
        (j.creative, j.cfg.cheat) = (true, true);
        click!(first, 0);
        click!(first, 0);
        assert_eq!(inv.carried.map(|s| (s.name(), s.count)), Some(("crafting_table", 2)));
        j.search = Edit::new("", 128);
        j.layout(&mut g, &sc, &inv);
        click!(first, 0);
        assert!(inv.carried.is_none());
        // 全部配方、每一类每一页都排一遍画一遍，不出错
        let mut cv = Canvas::new(1.0, g.atlas.white);
        j.show(View::all(&table().iter().map(|c| c.uid).collect::<Vec<_>>()));
        for _ in 0..table().len() {
            for _ in 0..3 {
                j.layout(&mut g, &sc, &inv);
                j.draw(&mut g, &mut cv);
                j.view.as_mut().unwrap().act(Hit::RecipePage(1));
            }
            j.view.as_mut().unwrap().act(Hit::Category(1));
        }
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
