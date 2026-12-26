//! 资源包选择界面（openspec 变更 texture-packs-out，design.md D5）。
//! 照原版 26.3 的 `PackSelectionScreen`、`PackSelectionModel`、`TransferableSelectionList`。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use assets::packs::{Compat, Pack, VANILLA, discover};
use serde_json::Value;
use winit::keyboard::KeyCode;

use super::super::atlas::Rect;
use super::super::canvas::Canvas;
use super::super::Gui;

/// 表头高、页脚高（`HeaderAndFooterLayout`）。
pub const HEADER: f32 = 49.0;
pub const FOOTER: f32 = 33.0;
/// 一列多宽；两列各离中线多远。
const WIDTH: f32 = 200.0;
const GAP: f32 = 15.0;
/// 列表里的标题行、一个包一行多高。
const TITLE: f32 = 13.0;
const ROW: f32 = 36.0;
const BAR: f32 = 6.0;
const GRAY: u32 = 0xFF80_8080;
const RED: u32 = 0xFF77_0000;
/// 文件夹变了以后等 20 刻再重读（`RELOAD_COOLDOWN`）。
const COOLDOWN: Duration = Duration::from_secs(1);

/// 选中的和没选的（`PackSelectionModel`）。都是最上面的在最前，写编号。
#[derive(Clone, Default, Debug)]
pub struct Choice {
    pub found: Vec<Arc<Pack>>,
    pub selected: Vec<String>,
    pub unselected: Vec<String>,
}

impl Choice {
    /// `selected` 里没有的包去掉；没有"默认"就补在最下面（它必选，默认的位置是最下）。
    pub fn new(selected: Vec<String>, found: Vec<Arc<Pack>>) -> Self {
        let mut c = Self { selected, ..Self::default() };
        c.refresh(found);
        c
    }

    /// 文件夹重读过（`findNewPacks`）。
    pub fn refresh(&mut self, found: Vec<Arc<Pack>>) {
        self.selected.retain(|id| id == VANILLA || found.iter().any(|p| &p.id == id));
        if !self.selected.iter().any(|id| id == VANILLA) {
            self.selected.push(VANILLA.into());
        }
        self.unselected = found.iter().map(|p| p.id.clone()).filter(|id| !self.selected.contains(id)).collect();
        self.found = found;
    }

    pub fn pack(&self, id: &str) -> Option<&Arc<Pack>> {
        self.found.iter().find(|p| p.id == id)
    }

    pub fn select(&mut self, id: &str) {
        if let Some(i) = self.unselected.iter().position(|x| x == id) {
            let id = self.unselected.remove(i);
            self.selected.insert(0, id);
        }
    }

    pub fn unselect(&mut self, id: &str) {
        if let Some(i) = self.selected.iter().position(|x| x == id && x != VANILLA) {
            let id = self.selected.remove(i);
            self.unselected.insert(0, id);
        }
    }

    /// 能不能往上（-1）、往下（1）挪。
    fn can_move(&self, id: &str, by: isize) -> bool {
        self.selected.iter().position(|x| x == id).and_then(|i| i.checked_add_signed(by)).is_some_and(|i| i < self.selected.len())
    }

    pub fn shift(&mut self, id: &str, by: isize) {
        if self.can_move(id, by)
            && let Some(i) = self.selected.iter().position(|x| x == id)
        {
            self.selected.swap(i, i.wrapping_add_signed(by));
        }
    }
}

/// 点在图标的哪一块。
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Select,
    Unselect,
    Up,
    Down,
}

/// 点了、按了以后要菜单做的事。
#[derive(Debug, PartialEq)]
pub enum Ask {
    /// 这个包不兼容，先问一句。
    Confirm(String),
}

/// 一列在屏幕上的样子。
struct Column {
    x: f32,
    ids: Vec<String>,
    max: f32,
}

impl Column {
    fn row_width(&self) -> f32 {
        WIDTH - 4.0 - if self.max > 0.0 { BAR } else { 0.0 }
    }
}

pub struct Packs {
    dir: PathBuf,
    pub choice: Choice,
    pub search: String,
    /// 选中的一行（键盘用）。
    pub current: Option<String>,
    scroll: [f32; 2],
    /// 两列各能滚多少；鼠标在哪一列；鼠标是不是在能点的地方（都是上次画的时候的）。
    max: [f32; 2],
    side: usize,
    hot: bool,
    dragging: Option<usize>,
    size: (f32, f32),
    /// 图标在图集里的位置；None = 没有 `pack.png`。
    icons: HashMap<String, Option<Rect>>,
    /// 标题、说明的文字（翻译过、带 § 颜色码）。
    texts: HashMap<String, (String, String)>,
    /// 上次看文件夹时的样子、什么时候看的、变了以后什么时候重读。
    seen: Vec<(PathBuf, Option<SystemTime>, u64)>,
    looked: Instant,
    reload_at: Option<Instant>,
}

impl Packs {
    pub fn open(dir: PathBuf, selected: Vec<String>) -> Self {
        // PackRepository：文件夹没有就建一个
        if let Err(e) = std::fs::create_dir_all(&dir) {
            eprintln!("建不了资源包文件夹 {}：{e}", dir.display());
        }
        let found = discover(&dir);
        let seen = listing(&dir);
        let choice = Choice::new(selected, found);
        Self { dir, choice, search: String::new(), current: None, scroll: [0.0; 2], max: [0.0; 2], side: 0, hot: false, dragging: None, size: (0.0, 0.0), icons: HashMap::new(), texts: HashMap::new(), seen, looked: Instant::now(), reload_at: None }
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn reload(&mut self) {
        self.choice.refresh(discover(&self.dir));
        self.seen = listing(&self.dir);
        self.reload_at = None;
        self.icons.clear();
        self.texts.clear();
    }

    /// 每帧看一眼：文件夹变了，等一秒没再变就重读。
    fn watch(&mut self) {
        if self.looked.elapsed() >= Duration::from_millis(500) {
            self.looked = Instant::now();
            let now = listing(&self.dir);
            if now != self.seen {
                (self.seen, self.reload_at) = (now, Some(Instant::now() + COOLDOWN));
            }
        }
        if self.reload_at.is_some_and(|t| Instant::now() >= t) {
            self.reload();
        }
    }

    fn view(&self) -> f32 {
        (self.size.1 - HEADER - FOOTER).max(0.0)
    }

    /// 这一行的标题和说明。
    fn text(&mut self, g: &Gui, id: &str) -> (String, String) {
        if let Some(t) = self.texts.get(id) {
            return t.clone();
        }
        let t = if id == VANILLA {
            // PackSource.BUILT_IN：说明后面加"（内置）"
            let builtin = g.tr("pack.source.builtin");
            (g.tr("resourcePack.vanilla.name"), crate::options::format(&g.tr("pack.nameAndSource"), &[&g.tr("resourcePack.vanilla.description"), &builtin]))
        } else {
            let p = self.choice.pack(id);
            (p.map_or(String::new(), |p| p.title.clone()), p.map_or(String::new(), |p| component(&p.description, &|k| g.tr(k))))
        };
        self.texts.insert(id.into(), t.clone());
        t
    }

    fn columns(&mut self, g: &Gui) -> [Column; 2] {
        let want = if self.search.trim().is_empty() { String::new() } else { self.search.to_lowercase() };
        let lists = [self.choice.unselected.clone(), self.choice.selected.clone()].map(|ids| -> Vec<String> {
            let hit = |id: &String| {
                let (title, about) = self.text(g, id);
                want.is_empty() || [id, &title, &plain(&about)].iter().any(|s| s.to_lowercase().contains(&want))
            };
            ids.into_iter().filter(hit).collect()
        });
        let (cx, view) = ((self.size.0 / 2.0).floor(), self.view());
        let xs = [cx - GAP - WIDTH, cx + GAP];
        let mut k = 0;
        lists.map(|ids| {
            let max = (TITLE + ids.len() as f32 * ROW + 4.0 - view).max(0.0);
            (self.scroll[k], self.max[k]) = (self.scroll[k].clamp(0.0, max), max);
            k += 1;
            Column { x: xs[k - 1], ids, max }
        })
    }

    /// 第 `i` 行图标左上角的 y。
    fn row_y(&self, column: usize, i: usize) -> f32 {
        HEADER + 2.0 + TITLE + i as f32 * ROW - self.scroll[column].floor() + 2.0
    }

    fn compat(&self, id: &str) -> Compat {
        self.choice.pack(id).map_or(Compat::Compatible, |p| p.compat)
    }

    /// 图标上 (`dx`, `dy`) 这一点管什么。
    fn part(&self, id: &str, dx: f32, dy: f32) -> Option<Part> {
        if !(0.0..32.0).contains(&dx) || !(0.0..32.0).contains(&dy) {
            return None;
        }
        if !self.choice.selected.iter().any(|x| x == id) {
            return Some(Part::Select);
        }
        match (dx < 16.0, dy < 16.0) {
            (true, _) => (id != VANILLA).then_some(Part::Unselect),
            (false, true) => self.choice.can_move(id, -1).then_some(Part::Up),
            (false, false) => self.choice.can_move(id, 1).then_some(Part::Down),
        }
    }

    /// 鼠标下面是哪一行：(哪一列, 编号, 离图标左上角多远)。
    fn at(&mut self, g: &Gui) -> Option<(usize, String, f32, f32)> {
        let (mx, my) = g.mouse;
        if my < HEADER || my >= HEADER + self.view() {
            return None;
        }
        let cols = self.columns(g);
        for (k, c) in cols.iter().enumerate() {
            if mx < c.x + 2.0 || mx >= c.x + 2.0 + c.row_width() {
                continue;
            }
            for (i, id) in c.ids.iter().enumerate() {
                let y = self.row_y(k, i);
                if my >= y - 2.0 && my < y - 2.0 + ROW {
                    return Some((k, id.clone(), mx - c.x - 4.0, my - y));
                }
            }
        }
        None
    }

    /// 鼠标在能点的地方。
    pub fn pointing(&self) -> bool {
        self.hot
    }

    /// 有一列能滚。
    pub fn scrolls(&self) -> bool {
        self.max.iter().any(|&m| m > 0.0)
    }

    /// 界面多大（画之前、点之前都要先知道）。
    pub fn resize(&mut self, size: (f32, f32)) {
        self.size = size;
    }

    /// 左键。返回 (点中了没有, 要不要先问)。
    pub fn click(&mut self, g: &Gui) -> (bool, Option<Ask>) {
        let (mx, my) = g.mouse;
        if my >= HEADER && my < HEADER + self.view() {
            for (k, c) in self.columns(g).iter().enumerate() {
                if c.max > 0.0 && mx >= c.x + WIDTH - BAR && mx < c.x + WIDTH {
                    self.dragging = Some(k);
                    return (true, None);
                }
            }
        }
        let Some((_, id, dx, dy)) = self.at(g) else { return (false, None) };
        let ask = match self.part(&id, dx, dy) {
            Some(p) => self.act(&id, p),
            None => None,
        };
        self.current = Some(id);
        (true, ask)
    }

    fn act(&mut self, id: &str, p: Part) -> Option<Ask> {
        match p {
            Part::Select if self.compat(id) != Compat::Compatible => return Some(Ask::Confirm(id.into())),
            Part::Select => self.choice.select(id),
            Part::Unselect => self.choice.unselect(id),
            Part::Up => self.choice.shift(id, -1),
            Part::Down => self.choice.shift(id, 1),
        }
        None
    }

    pub fn release(&mut self) {
        self.dragging = None;
    }

    pub fn drag(&mut self, g: &Gui, dy: f32) {
        if let Some(k) = self.dragging {
            let (max, view) = (self.columns(g)[k].max, self.view());
            self.scroll[k] = (self.scroll[k] + dy * (max / (view - thumb(view, max)).max(1.0)).max(1.0)).clamp(0.0, max);
        }
    }

    /// 滚轮：滚鼠标下面的那一列（一格半行，`scrollRate`）。
    pub fn wheel(&mut self, dy: f32) {
        let k = self.side;
        self.scroll[k] = (self.scroll[k] - dy * ROW / 2.0).clamp(0.0, self.max[k]);
    }

    /// 键盘：上下换行，回车选中或取消，Shift+上下挪位置。返回 (用掉了没有, 要不要先问)。
    pub fn key(&mut self, g: &Gui, code: KeyCode, shift: bool) -> (bool, Option<Ask>) {
        let Some(id) = self.current.clone() else { return (false, None) };
        let by = match code {
            KeyCode::ArrowUp => -1,
            KeyCode::ArrowDown => 1,
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => {
                let chosen = self.choice.selected.contains(&id);
                let part = if chosen { (id != VANILLA).then_some(Part::Unselect) } else { Some(Part::Select) };
                return (true, part.and_then(|p| self.act(&id, p)));
            }
            _ => return (false, None),
        };
        if shift {
            self.choice.shift(&id, by);
        } else {
            let cols = self.columns(g);
            if let Some((k, i)) = cols.iter().enumerate().find_map(|(k, c)| Some((k, c.ids.iter().position(|x| x == &id)?)))
                && let Some(next) = i.checked_add_signed(by).and_then(|i| cols[k].ids.get(i))
            {
                self.current = Some(next.clone());
                let y = self.row_y(k, cols[k].ids.iter().position(|x| x == next).unwrap_or(0));
                // 滚到看得见
                if y - 2.0 < HEADER + 2.0 {
                    self.scroll[k] -= HEADER + 4.0 - y;
                } else if y + ROW > HEADER + self.view() {
                    self.scroll[k] += y + ROW - HEADER - self.view();
                }
            }
        }
        (true, None)
    }

    fn icon(&mut self, g: &mut Gui, id: &str) -> Option<Rect> {
        // 官方资源的 pack.png 在 jar 的根目录
        if let Some(r) = self.icons.get(id) {
            return r.or_else(|| g.tex("misc/unknown_pack"));
        }
        let img = if id == VANILLA { g.root_png("pack.png") } else { self.choice.pack(id).and_then(|p| p.icon()) };
        // 图集只进不出，包的图标一律缩成 64×64，占过的格子按编号接着用
        let r = img.map(|i| g.pack_icon(id, shrink(&i, ICON)));
        self.icons.insert(id.into(), r);
        r.or_else(|| g.tex("misc/unknown_pack"))
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, inworld: bool) {
        self.watch();
        let hover = self.at(g);
        self.side = (g.mouse.0 >= self.size.0 / 2.0) as usize;
        self.hot = hover.as_ref().is_some_and(|(_, id, dx, dy)| self.part(id, *dx, *dy).is_some());
        let cols = self.columns(g);
        let (top, view) = (HEADER, self.view());
        let name = |n: &str| format!("gui/{}{n}", if inworld { "inworld_" } else { "" });
        for (k, c) in cols.iter().enumerate() {
            if let Some(r) = g.tex(&name("menu_list_background")) {
                cv.tile(r, c.x, top, WIDTH, view, 32.0, 32.0, self.scroll[k].floor());
            }
            let old = cv.clip(c.x, top, c.x + WIDTH, top + view);
            let title = format!("§l§n{}", g.tr(["pack.available.title", "pack.selected.title"][k]));
            let tw = g.font.width_fmt(&title, &mut g.atlas, false);
            let ty = top + 2.0 + 2.0 - self.scroll[k].floor();
            g.font.draw_fmt(cv, &mut g.atlas, &title, (c.x + 2.0 + c.row_width() / 2.0 - tw / 2.0).floor(), ty, 0xFFFF_FFFF, true, false);
            for (i, id) in c.ids.iter().enumerate() {
                let y = self.row_y(k, i);
                if y + ROW < top || y > top + view {
                    continue;
                }
                let at = hover.as_ref().filter(|h| h.0 == k && &h.1 == id).map(|h| (h.2, h.3));
                self.draw_row(g, cv, id, c, y, at);
            }
            cv.unclip(old);
            for (n, y) in [("header_separator", top - 2.0), ("footer_separator", top + view)] {
                if let Some(r) = g.tex(&name(n)) {
                    cv.tile(r, c.x, y, WIDTH, 2.0, 32.0, 2.0, 0.0);
                }
            }
            if c.max > 0.0 {
                let (x, t) = (c.x + WIDTH - BAR, thumb(view, c.max));
                if let Some(r) = g.sprite("widget/scroller_background") {
                    cv.nine_slice(r, x, top, BAR, view, [1.0; 4], 0xFFFF_FFFF, false);
                }
                if let Some(r) = g.sprite("widget/scroller") {
                    cv.nine_slice(r, x, top + (self.scroll[k] * (view - t) / c.max).floor(), BAR, t, [1.0; 4], 0xFFFF_FFFF, false);
                }
            }
        }
    }

    fn draw_row(&mut self, g: &mut Gui, cv: &mut Canvas, id: &str, c: &Column, y: f32, at: Option<(f32, f32)>) {
        let (x, w) = (c.x + 4.0, c.row_width());
        let chosen = self.current.as_deref() == Some(id);
        if chosen {
            // AbstractSelectionList.extractSelection
            cv.fill(x - 2.0, y - 2.0, x - 2.0 + w, y + 34.0, 0xFFFF_FFFF);
            cv.fill(x - 1.0, y - 1.0, x - 3.0 + w, y + 33.0, 0xFF00_0000);
        }
        let compat = self.compat(id);
        if compat != Compat::Compatible {
            cv.fill(x - 1.0, y - 1.0, x + w - 3.0, y + 33.0, RED);
        }
        if let Some(r) = self.icon(g, id) {
            cv.blit(r, x, y, 32.0, 32.0);
        }
        let (mut title, mut about) = self.text(g, id);
        if at.is_some() || chosen {
            cv.fill(x, y, x + 32.0, y + 32.0, 0xA090_9090);
            if let Some(why) = compat.key() {
                (title, about) = (g.tr("pack.incompatible"), g.tr(&format!("pack.incompatible.{why}")));
            }
            let under = at.and_then(|(dx, dy)| self.part(id, dx, dy));
            let selected = self.choice.selected.iter().any(|s| s == id);
            let parts = [
                (Part::Select, "select", !selected),
                (Part::Unselect, "unselect", selected && id != VANILLA),
                (Part::Up, "move_up", selected && self.choice.can_move(id, -1)),
                (Part::Down, "move_down", selected && self.choice.can_move(id, 1)),
            ];
            for (p, n, _) in parts.into_iter().filter(|p| p.2) {
                let lit = if under == Some(p) { "_highlighted" } else { "" };
                if let Some(r) = g.sprite(&format!("transferable_list/{n}{lit}")) {
                    cv.blit(r, x, y, 32.0, 32.0);
                }
            }
        }
        let room = 157.0 - if c.max > 0.0 { BAR } else { 0.0 };
        let title = wrap(g, &title, room, 1, true);
        g.font.draw_fmt(cv, &mut g.atlas, title.first().map_or("", |s| s), x + 34.0, y + 1.0, 0xFFFF_FFFF, true, false);
        for (i, l) in wrap(g, &about, room, 2, false).iter().enumerate() {
            g.font.draw_fmt(cv, &mut g.atlas, l, x + 34.0, y + 12.0 + i as f32 * 9.0, GRAY, true, false);
        }
    }

    /// 测试用：点一个包图标上的 `select`、`unselect`、`up`、`down`。
    #[cfg(test)]
    pub fn test_press(&mut self, id: &str, part: &str) -> Option<Ask> {
        let (dx, dy) = match part {
            "select" | "unselect" => (4.0, 4.0),
            "up" => (24.0, 4.0),
            "down" => (24.0, 24.0),
            _ => panic!("没有 {part}"),
        };
        let p = self.part(id, dx, dy).unwrap_or_else(|| panic!("{id} 现在不能 {part}"));
        self.act(id, p)
    }

    /// 测试用：现在两列里各是哪些（没选的、选中的）。
    #[cfg(test)]
    pub fn test_columns(&mut self, g: &Gui) -> [Vec<String>; 2] {
        self.columns(g).map(|c| c.ids)
    }

    /// 图标中间那块在屏幕上的位置，试玩视图点它用。
    pub fn spot(&mut self, g: &Gui, id: &str) -> Option<(f32, f32)> {
        let cols = self.columns(g);
        let (k, i) = cols.iter().enumerate().find_map(|(k, c)| Some((k, c.ids.iter().position(|x| x == id)?)))?;
        Some((cols[k].x + 8.0, self.row_y(k, i) + 8.0))
    }
}

fn thumb(view: f32, max: f32) -> f32 {
    (view * view / (view + max)).floor().clamp(32.0, (view - 8.0).max(32.0))
}

/// 文件夹里一层加上各子文件夹一层的样子（原版的监视也只看这两层）。
fn listing(dir: &std::path::Path) -> Vec<(PathBuf, Option<SystemTime>, u64)> {
    let mut out = Vec::new();
    let mut add = |dir: &std::path::Path| {
        let mut sub = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let m = e.metadata().ok();
            if m.as_ref().is_some_and(|m| m.is_dir()) {
                sub.push(e.path());
            }
            out.push((e.path(), m.as_ref().and_then(|m| m.modified().ok()), m.map_or(0, |m| m.len())));
        }
        sub
    };
    for d in add(dir) {
        add(&d);
    }
    out.sort();
    out
}

/// 图标存成多大。
pub const ICON: u32 = 64;

/// 缩放到 n×n：每个点取原图那一块的平均。
fn shrink(i: &assets::Rgba, n: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (x0, y0) = (x * i.width / n, y * i.height / n);
            let (x1, y1) = (((x + 1) * i.width).div_ceil(n).max(x0 + 1), ((y + 1) * i.height).div_ceil(n).max(y0 + 1));
            let (mut c, mut a, mut k) = ([0u64; 3], 0u64, 0u64);
            for q in y0..y1.min(i.height) {
                for p in x0..x1.min(i.width) {
                    let v = i.get(p, q);
                    (0..3).for_each(|j| c[j] += v[j] as u64 * v[3] as u64);
                    a += v[3] as u64;
                    k += 1;
                }
            }
            out.extend(c.map(|v| v.checked_div(a).unwrap_or(0) as u8));
            out.push(a.checked_div(k).unwrap_or(0) as u8);
        }
    }
    out
}

/// 文本组件 → 带 § 颜色码的一行字（换行留着）。
pub fn component(v: &Value, tr: &dyn Fn(&str) -> String) -> String {
    let mut out = String::new();
    write(v, tr, "", &mut out, 0);
    out
}

fn write(v: &Value, tr: &dyn Fn(&str) -> String, outer: &str, out: &mut String, depth: u32) {
    // 坏文件里嵌套太深的不往下看
    if depth > 32 {
        return;
    }
    match v {
        Value::String(s) => {
            out.push_str("§r");
            out.push_str(outer);
            out.push_str(s);
        }
        Value::Array(l) => {
            // 第一个是父，后面的接在它后面、继承它的样式
            let Some((first, rest)) = l.split_first() else { return };
            write(first, tr, outer, out, depth + 1);
            let st = style(first, outer);
            rest.iter().for_each(|c| write(c, tr, &st, out, depth + 1));
        }
        Value::Object(o) => {
            let st = style(v, outer);
            out.push_str("§r");
            out.push_str(&st);
            if let Some(t) = o.get("text").and_then(Value::as_str) {
                out.push_str(t);
            } else if let Some(k) = o.get("translate").and_then(Value::as_str) {
                let known = tr(k);
                let pattern = if known == k { o.get("fallback").and_then(Value::as_str).unwrap_or(k).to_string() } else { known };
                let args: Vec<String> = o.get("with").and_then(Value::as_array).into_iter().flatten().map(|a| if a.is_object() || a.is_array() { component(a, tr) } else { a.as_str().map_or_else(|| a.to_string(), String::from) }).collect();
                out.push_str(&crate::options::format(&pattern, &args.iter().map(String::as_str).collect::<Vec<_>>()));
            }
            for c in o.get("extra").and_then(Value::as_array).into_iter().flatten() {
                write(c, tr, &st, out, depth + 1);
            }
        }
        Value::Number(_) | Value::Bool(_) => out.push_str(&v.to_string()),
        Value::Null => {}
    }
}

/// 组件的样式写成 § 码，接在外面的后面。
fn style(v: &Value, outer: &str) -> String {
    const NAMES: [&str; 16] = ["black", "dark_blue", "dark_green", "dark_aqua", "dark_red", "dark_purple", "gold", "gray", "dark_gray", "blue", "green", "aqua", "red", "light_purple", "yellow", "white"];
    let mut s = outer.to_string();
    if let Some(c) = v.get("color").and_then(Value::as_str) {
        if let Some(i) = NAMES.iter().position(|n| *n == c) {
            // 颜色码会清掉粗体这些，把外面的格式码补回来
            let keep: String = formats(outer);
            s = format!("§{i:x}{keep}");
        } else if let Some(hex) = c.strip_prefix('#').filter(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit())) {
            s = format!("§#{hex}{}", formats(outer));
        }
    }
    for (k, c) in [("bold", 'l'), ("italic", 'o'), ("underlined", 'n'), ("strikethrough", 'm')] {
        if v.get(k).and_then(Value::as_bool) == Some(true) {
            s.push('§');
            s.push(c);
        }
    }
    s
}

/// 只留格式码（粗体、斜体……）。
fn formats(codes: &str) -> String {
    let mut out = String::new();
    let mut it = codes.chars();
    while let Some(c) = it.next() {
        if c == '§' && let Some(k @ ('l' | 'o' | 'n' | 'm')) = it.next() {
            out.extend(['§', k]);
        }
    }
    out
}

/// 折成最多 `rows` 行，每行带上前面还在用的 § 码；放不下的最后一行：`dots` 时加"..."。
fn wrap(g: &mut Gui, s: &str, room: f32, rows: usize, dots: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (mut line, mut codes, mut it) = (String::new(), String::new(), s.chars().peekable());
    while let Some(c) = it.next() {
        if c == '§' {
            let Some(k) = it.next() else { break };
            let mut code = format!("§{k}");
            if k == '#' {
                code.extend(it.by_ref().take(6));
            }
            match k {
                'l' | 'o' | 'n' | 'm' => codes.push_str(&code),
                _ => codes = code.clone(),
            }
            line.push_str(&code);
            continue;
        }
        if c == '\n' {
            out.push(std::mem::replace(&mut line, codes.clone()));
            if out.len() == rows {
                return out;
            }
            continue;
        }
        line.push(c);
        if g.font.width_fmt(&line, &mut g.atlas, false) <= room {
            continue;
        }
        if out.len() + 1 == rows {
            line.pop();
            if dots {
                let end = g.text_width("...");
                while g.font.width_fmt(&line, &mut g.atlas, false) + end > room && line.pop().is_some() {}
                line.push_str("...");
            } else if let Some(i) = line.rfind(' ').filter(|_| c != ' ') {
                line.truncate(i);
            }
            out.push(line);
            return out;
        }
        // 有空格在空格处断，没有（中文）就按字断
        let cut = line.rfind(' ').filter(|&i| i > 0 && c != ' ').unwrap_or(line.len() - c.len_utf8());
        let rest = format!("{codes}{}", line[cut..].trim_start());
        line.truncate(cut);
        out.push(std::mem::replace(&mut line, rest));
    }
    out.push(line);
    out.truncate(rows);
    out
}

/// 拖进窗口的文件：分成像资源包的和不像的（`PackDetector.detectPackResources`）。
pub fn sort_drop(files: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let ok = |p: &PathBuf| if p.is_dir() { p.join("pack.mcmeta").is_file() } else { p.is_file() && p.extension().is_some_and(|e| e == "zip") };
    files.into_iter().partition(ok)
}

/// 复制进资源包文件夹，返回没复制成的文件名（已经有同名的不盖，`Util.copyBetweenDirs` 也会失败）。
pub fn copy_in(files: &[PathBuf], dir: &std::path::Path) -> Vec<String> {
    fn copy(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        if to.exists() {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        if !from.is_dir() {
            return std::fs::copy(from, to).map(drop);
        }
        std::fs::create_dir(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    }
    let mut failed = Vec::new();
    for f in files {
        let Some(n) = f.file_name() else { continue };
        if let Err(e) = copy(f, &dir.join(n)) {
            eprintln!("资源包 {} 复制不进 {}：{e}", n.to_string_lossy(), dir.display());
            failed.push(n.to_string_lossy().into_owned());
        }
    }
    failed
}

pub fn names(files: &[PathBuf]) -> String {
    files.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy()).collect::<Vec<_>>().join(", ")
}

/// 去掉 § 码。
fn plain(s: &str) -> String {
    let (mut out, mut it) = (String::new(), s.chars());
    while let Some(c) = it.next() {
        if c != '§' {
            out.push(c);
        } else if it.next() == Some('#') {
            it.by_ref().take(6).for_each(drop);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn components_become_codes() {
        let tr = |k: &str| if k == "a.b" { "甲 %s".to_string() } else { k.to_string() };
        assert_eq!(component(&json!("§a字"), &tr), "§r§a字");
        assert_eq!(component(&json!({"text": "红", "color": "red", "bold": true, "extra": [{"text": "蓝", "color": "blue"}, "尾"]}), &tr), "§r§c§l红§r§9§l蓝§r§c§l尾");
        assert_eq!(component(&json!([{"translate": "a.b", "with": ["乙"]}, {"text": "丙", "color": "#12ab34"}]), &tr), "§r甲 乙§r§#12ab34丙");
        assert_eq!(component(&json!({"translate": "x.y", "fallback": "没有"}), &tr), "§r没有");
    }

    #[test]
    fn wrap_keeps_codes_and_rows() {
        let mut g = Gui::new(None, None, "zh_cn");
        // 没有字体时每个字宽 6
        let l = wrap(&mut g, "§c一二三四五", 18.0, 2, false);
        assert_eq!(l, ["§c一二三", "§c四五"]);
        assert_eq!(wrap(&mut g, "一二三四五六七八", 30.0, 1, true), ["一二..."]);
        assert_eq!(wrap(&mut g, "一\n二\n三", 90.0, 2, false), ["一", "二"]);
    }
}
