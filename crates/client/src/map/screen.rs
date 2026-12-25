//! 大地图的界面：顶上搜索框、坐标、路标 / 设置按钮；右下角 + − 回到自己；拖动平移，滚轮缩放，右键菜单。
//!
//! 能点的东西画的时候顺便记下来（hot），点击按后画的优先去找，不用另外算一遍位置。

use super::bake::{BASE, K, KINDS};
use super::places::{self, Hit};
use super::tiles::{Tiles, View};
use super::waypoints::{COLORS, Point, Points};
use super::{Config, Scene, arrow, distance, pins};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::{Edit, Reply};
use glam::DVec3;
use modapi::client::map_source::{MapSource, PlaceKind};
use std::sync::Arc;
use winit::keyboard::KeyCode;

/// 最近：一格 16 个像素。
const NEAREST: f64 = 16.0;
const STEP: f64 = 1.25;
const BAR: f32 = 26.0;
const PANEL: f32 = 180.0;
const ROW: f32 = 22.0;

type Rect = [f32; 4];

pub enum In<'a> {
    Move,
    /// 0 左 1 右 2 中。
    Down(u16),
    Up,
    Wheel(f64),
    Key { code: KeyCode, text: Option<&'a str>, shift: bool, ctrl: bool, paste: &'a mut dyn FnMut() -> Option<String> },
    Commit(&'a str),
    Preedit(&'a str),
}

/// 要主程序去做的事。
pub enum Cmd {
    Close,
    /// 去哪；y = None 落在地面上。
    Teleport(f64, Option<f64>, f64),
    Copy(String),
    Click,
    SaveOptions,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Field {
    Search,
    Name,
    X,
    Y,
    Z,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Set {
    Minimap,
    Size,
    Zoom,
    Coords,
    Frame,
    Pins,
    Places,
    Deaths,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    /// 挡住下面的，点了没反应。
    Wall,
    Field(Field),
    Result(usize),
    Points,
    Settings,
    ZoomIn,
    ZoomOut,
    Home,
    /// 地图上、列表里的路标。
    Pin(usize),
    Row(usize),
    Eye(usize),
    New,
    Item(Do),
    Set(Set),
    Icon(usize),
    Color(u32),
    Done,
    Cancel,
    Delete,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Do {
    Go,
    Add,
    Copy,
    Edit,
    Delete,
}

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    None,
    Points,
    Settings,
}

struct Menu {
    at: (f32, f32),
    /// 点的是哪个路标；None = 地图上一点。
    point: Option<usize>,
    pos: [i32; 3],
    /// 那里的高度知不知道。
    known: bool,
}

struct Form {
    /// 改的是哪个；None = 新的。
    index: Option<usize>,
    name: Edit,
    xyz: [Edit; 3],
    icon: String,
    color: u32,
}

pub struct Screen {
    view: View,
    target: f64,
    /// 缩放时钉住的点：(屏幕, 图块坐标)。
    pin: Option<([f32; 2], [f64; 2])>,
    /// 正在移过去的地方。
    goal: Option<[f64; 2]>,
    /// 按住拖：(上次的位置, 一共挪了多少)。
    drag: Option<([f32; 2], f32)>,
    mouse: [f32; 2],
    search: Edit,
    results: Vec<Hit>,
    focus: Option<Field>,
    field: Option<Rect>,
    panel: Panel,
    scroll: f32,
    menu: Option<Menu>,
    form: Option<Form>,
    hot: Vec<(Rect, Spot)>,
    me: DVec3,
    creative: bool,
    /// 世界的数据来源；没有登记的世界没有边界、经纬度和地名。
    source: Option<Arc<dyn MapSource>>,
    /// 鼠标下面：高度、地貌。
    under: Option<(i32, u8)>,
    pub changed: bool,
    cmds: Vec<Cmd>,
}

fn inside(r: Rect, m: (f32, f32)) -> bool {
    m.0 >= r[0] && m.1 >= r[1] && m.0 < r[0] + r[2] && m.1 < r[1] + r[3]
}

fn degrees((lat, lon): (f64, f64)) -> String {
    format!("{}{:.3}° {}{:.3}°", if lat < 0.0 { "南纬" } else { "北纬" }, lat.abs(), if lon < 0.0 { "西经" } else { "东经" }, lon.abs())
}

impl Screen {
    pub fn new(pos: DVec3, zoom: f64) -> Self {
        Self {
            view: View { u: pos.x, v: pos.z - K * (pos.y - BASE), zoom, rect: [0.0; 4] },
            target: zoom,
            pin: None,
            goal: None,
            drag: None,
            mouse: [-1.0; 2],
            search: Edit::new("", 40),
            results: Vec::new(),
            focus: None,
            field: None,
            panel: Panel::None,
            scroll: 0.0,
            menu: None,
            form: None,
            hot: Vec::new(),
            me: pos,
            creative: false,
            source: None,
            under: None,
            changed: false,
            cmds: Vec::new(),
        }
    }

    pub fn zoom(&self) -> f64 {
        self.target
    }

    /// 测试用：直接跳到某处、某个缩放。
    pub fn look(&mut self, x: f64, z: f64, zoom: f64) {
        (self.view.u, self.view.v, self.view.zoom, self.target) = (x, z, zoom, zoom);
    }

    pub fn test(&mut self, what: &str) {
        match what {
            "settings" => self.panel = Panel::Settings,
            "menu" => self.menu = Some(Menu { at: (200.0, 120.0), point: None, pos: [0, 64, 0], known: true }),
            s => {
                self.focus = Some(Field::Search);
                self.search = Edit::new(s, 40);
                self.results = places::search(s, &[], self.source.as_deref(), 8);
            }
        }
    }

    /// 测试用：换成这个世界的数据来源（平时画的时候从图块那里拿）。
    #[cfg(test)]
    pub fn test_source(&mut self, s: Option<Arc<dyn MapSource>>) {
        self.source = s;
    }

    /// 测试用：在搜索框里打上 `q`，返回结果每一行的字。
    #[cfg(test)]
    pub fn test_search(&mut self, q: &str) -> Vec<String> {
        self.test(q);
        self.results.iter().map(|h| self.row(h, &[]).0).collect()
    }

    /// 测试用：[`Self::test_search`] 的结果每一行右边写的种类。
    #[cfg(test)]
    pub fn test_kinds(&mut self) -> Vec<&'static str> {
        self.results.iter().map(|h| self.row(h, &[]).1).collect()
    }

    /// 测试用：打开设置，返回底下写的数据出处。
    #[cfg(test)]
    pub fn test_settings(&mut self) -> Vec<String> {
        self.test("settings");
        self.credits().into_iter().map(String::from).collect()
    }

    /// 世界的四条边（西、北、东、南）。
    fn edges(&self) -> Option<[f64; 4]> {
        self.source.as_ref().map(|s| s.edges())
    }

    /// 设置底下写的数据出处。
    fn credits(&self) -> Vec<&str> {
        self.source.as_ref().map_or_else(Vec::new, |s| s.credits().to_vec())
    }

    /// 搜索结果的一行：字、种类。
    fn row(&self, hit: &Hit, points: &[Point]) -> (String, &'static str) {
        match hit {
            Hit::Point(i) => (points.get(*i).map(|p| p.name.clone()).unwrap_or_default(), "路标"),
            Hit::Place(i) => match self.source.as_ref().and_then(|s| s.places().get(*i)) {
                Some(p) => (if p.name == p.english { p.name.clone() } else { format!("{}  {}", p.name, p.english) }, places::kind_name(p.kind)),
                None => Default::default(),
            },
            Hit::Block(a, b) => (format!("X {a:.0}  Z {b:.0}"), "坐标"),
            Hit::Degrees(a, b) => (degrees((*a, *b)), "经纬度"),
        }
    }

    pub fn show_points(&mut self) {
        self.panel = Panel::Points;
    }

    /// 正在打字的框（输入法放哪）。
    pub fn typing(&self) -> Option<Rect> {
        self.focus.and(self.field)
    }

    /// 有没有对话框、输入框开着（按 M 时不关地图）。
    pub fn busy(&self) -> bool {
        self.focus.is_some()
    }

    pub fn new_point(&mut self, points: &Points, pos: [i32; 3], name: &str) {
        self.form = Some(Form { index: None, name: Edit::new(name, 40), xyz: pos.map(|v| Edit::new(&v.to_string(), 9)), icon: String::new(), color: points.next_color() });
        self.focus = Some(Field::Name);
        self.menu = None;
    }

    fn edit_point(&mut self, points: &Points, i: usize) {
        let Some(p) = points.list.get(i) else { return };
        self.form = Some(Form { index: Some(i), name: Edit::new(&p.name, 40), xyz: p.pos.map(|v| Edit::new(&v.to_string(), 9)), icon: p.icon.clone(), color: p.color });
        self.focus = Some(Field::Name);
        self.menu = None;
    }

    // ---------- 镜头 ----------

    fn furthest(&self) -> f64 {
        let r = self.view.rect;
        match self.edges() {
            Some(e) => ((r[2] - r[0]) as f64).min((r[3] - r[1]) as f64) / (e[2] - e[0]),
            None => 1.0 / 64.0,
        }
    }

    fn zoom_at(&mut self, steps: f64, at: Option<[f32; 2]>) {
        self.target = (self.target * STEP.powf(steps)).clamp(self.furthest(), NEAREST);
        let at = at.unwrap_or_else(|| {
            let r = self.view.rect;
            [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]
        });
        self.pin = Some((at, self.view.to_map(at[0], at[1])));
        self.goal = None;
    }

    fn fly(&mut self, x: f64, y: Option<f64>, z: f64, zoom: Option<f64>) {
        self.goal = Some([x, z - K * (y.unwrap_or(BASE) - BASE)]);
        self.pin = None;
        if let Some(t) = zoom {
            self.target = t.clamp(self.furthest(), NEAREST);
        }
    }

    fn step(&mut self, dt: f32) {
        let k = 1.0 - (-14.0 * dt as f64).exp();
        self.target = self.target.clamp(self.furthest(), NEAREST);
        let edges = self.edges();
        let v = &mut self.view;
        let l = v.zoom.log2() + (self.target.log2() - v.zoom.log2()) * k;
        v.zoom = if (l - self.target.log2()).abs() < 0.002 { self.target } else { l.exp2() };
        if let Some((at, m)) = self.pin {
            v.pin(at[0], at[1], m[0], m[1]);
            if v.zoom == self.target {
                self.pin = None;
            }
        }
        if let Some([u, w]) = self.goal {
            let (du, dv) = (u - v.u, w - v.v);
            // 太远就先跳到附近，不然一路闪过去全是没加载的图
            let far = du.hypot(dv) * v.zoom;
            let k = if far > 3000.0 { 1.0 - 3000.0 / far * (1.0 - k) } else { k };
            (v.u, v.v) = (v.u + du * k, v.v + dv * k);
            if far < 0.5 && v.zoom == self.target {
                (v.u, v.v, self.goal) = (u, w, None);
            }
        }
        // 不许拖出世界
        if let Some(e) = edges {
            let fit = |at: f64, a: f64, b: f64, half: f64| if b - a <= half * 2.0 { (a + b) / 2.0 } else { at.clamp(a + half, b - half) };
            let (hw, hh) = ((v.rect[2] - v.rect[0]) as f64 / 2.0 / v.zoom, (v.rect[3] - v.rect[1]) as f64 / 2.0 / (v.zoom * View::squash(v.zoom)));
            v.u = fit(v.u, e[0], e[2], hw);
            v.v = fit(v.v, e[1], e[3], hh);
        }
    }

    /// 在不在世界里（缩到最小时两边是空的）。
    fn within(&self, x: i32, z: i32) -> bool {
        self.edges().is_none_or(|e| (e[0]..e[2]).contains(&(x as f64)) && (e[1]..e[3]).contains(&(z as f64)))
    }

    /// 地图上这一点在世界里的位置；第二个 = 高度知不知道。
    fn ground(&self, tiles: &Tiles, x: f32, y: f32) -> ([i32; 3], bool) {
        let [u, v] = self.view.to_map(x, y);
        let h = tiles.pick(&self.view, u, v).map(|p| p.0);
        let z = v + K * (h.map_or(BASE, |h| h as f64) - BASE);
        ([u.floor() as i32, h.unwrap_or(63) + 1, z.floor() as i32], h.is_some())
    }

    // ---------- 画 ----------

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, tiles: &mut Tiles, points: &mut Points, s: &mut Scene) {
        let (w, h) = g.size;
        let k = cv.scale;
        self.view.rect = [0.0, 0.0, w * k, h * k];
        (self.me, self.creative) = (s.pos, s.creative);
        if self.source.is_none()
            && let Some(src) = tiles.source()
        {
            self.source = Some(src.clone());
            // 第一次画之前就搜过的，补上地名
            self.results = places::search(&self.search.text(), &points.list, self.source.as_deref(), 8);
        }
        self.step(s.dt);
        self.hot.clear();
        self.field = None;
        tiles.draw(cv, &self.view, true);
        let [u, v] = self.view.to_map(self.mouse[0], self.mouse[1]);
        self.under = tiles.pick(&self.view, u, v);
        if s.config.places && let Some(src) = self.source.clone() {
            self.draw_places(g, cv, tiles, &*src);
        }
        // 路标：下面的盖住上面的
        let mut order: Vec<usize> = (0..points.list.len()).filter(|&i| !points.list[i].hidden).collect();
        order.sort_by_key(|&i| points.list[i].pos[2]);
        for i in order {
            let p = &points.list[i];
            let [x, y] = self.view.project(p.center()).map(|v| (v / k).round());
            if x < -20.0 || x > w + 20.0 || y < -10.0 || y > h + 40.0 {
                continue;
            }
            let r = p.draw(g, cv, x, y, true, 1.0, 1.0);
            self.hot.push((r, Spot::Pin(i)));
            if inside(r, g.mouse) || self.view.zoom * 8.0 > k as f64 {
                let tw = g.text_width(&p.name);
                let (tx, ty) = (x - (tw / 2.0).floor(), y + 3.0);
                cv.fill(tx - 2.0, ty - 1.0, tx + tw + 1.0, ty + 9.0, 0x8000_0000);
                g.text(cv, &p.name, tx, ty, 0xFFFF_FFFF, true);
            }
        }
        let [x, y] = self.view.project(s.pos);
        arrow(g, cv, x, y, s.yaw, 2.0);

        self.draw_bar(g, cv, tiles);
        self.draw_corner(g, cv, tiles);
        match self.panel {
            Panel::None => {}
            Panel::Points => self.draw_points(g, cv, points),
            Panel::Settings => self.draw_settings(g, cv, s.config),
        }
        self.draw_results(g, cv, points);
        self.draw_menu(g, cv);
        self.draw_form(g, cv);
        self.draw_hint(g, cv, points);
    }

    fn draw_places(&mut self, g: &mut Gui, cv: &mut Canvas, tiles: &Tiles, src: &dyn MapSource) {
        let e = src.edges();
        let k = cv.scale;
        // 相当于网络地图的第几级
        let z = ((e[2] - e[0]) * self.view.zoom / k as f64 / 256.0).log2() as f32;
        let (w, h) = g.size;
        // 先占住界面上写字、放按钮的地方
        let mut used: Vec<Rect> = vec![[0.0, h - 26.0, 110.0, 26.0], [w / 2.0 - 80.0, h - 17.0, 160.0, 17.0], [w - 28.0, h - 92.0, 28.0, 92.0], [w / 2.0 - 70.0, 0.0, 140.0, BAR + 14.0]];
        let steep = self.view.zoom > 1.0 / 64.0;
        for p in src.places().iter().take_while(|p| p.rank <= z + 1.0) {
            // 大的地名放近了就不写（已经在它里面了）
            let gone = match p.kind {
                PlaceKind::Continent => 3.5,
                PlaceKind::Ocean => p.rank + 4.0,
                PlaceKind::Bay | PlaceKind::Range | PlaceKind::Plain | PlaceKind::Island => p.rank + 5.0,
                _ => 99.0,
            };
            if z > gone || p.kind == PlaceKind::City && p.rank > z + 0.3 {
                continue;
            }
            let (x, zz) = src.block_of(p.lat, p.lon);
            let mut at = self.view.to_screen(x, zz).map(|v| v / k);
            if at[0] < -60.0 || at[0] > w + 60.0 || at[1] < -300.0 || at[1] > h + 300.0 {
                continue;
            }
            if steep {
                let high = self.height(tiles, x, zz);
                at = self.view.project(DVec3::new(x, high, zz)).map(|v| v / k);
            }
            let (x, y) = (at[0].round(), at[1].round());
            let tw = g.text_width(&p.name);
            let dot = matches!(p.kind, PlaceKind::Metropolis | PlaceKind::City | PlaceKind::Peak);
            let r = if dot { [x - 3.0, y - 5.0, tw + 10.0, 10.0] } else { [x - (tw / 2.0).floor(), y - 5.0, tw, 10.0] };
            if r[1] < BAR || r[1] > h || used.iter().any(|o| r[0] < o[0] + o[2] + 4.0 && o[0] < r[0] + r[2] + 4.0 && r[1] < o[1] + o[3] + 2.0 && o[1] < r[1] + r[3] + 2.0) {
                continue;
            }
            used.push(r);
            let color = match p.kind {
                PlaceKind::Ocean | PlaceKind::Bay => 0xFFA9_D4FF,
                PlaceKind::Range | PlaceKind::Peak => 0xFFFF_E2B8,
                PlaceKind::Continent => 0xFFFF_F3A0,
                PlaceKind::Plain | PlaceKind::Island => 0xFFE6_E6D0,
                _ => 0xFFFF_FFFF,
            };
            if dot {
                let (a, c) = (1.5, if p.kind == PlaceKind::Peak { 0xFFFF_E2B8 } else { 0xFFFF_FFFF });
                cv.fill(x - a - 0.5, y - a - 0.5, x + a + 0.5, y + a + 0.5, 0xFF10_1418);
                cv.fill(x - a + 0.5, y - a + 0.5, x + a - 0.5, y + a - 0.5, c);
                g.text(cv, &p.name, x + 5.0,y - 4.0, color, true);
            } else {
                g.text(cv, &p.name, r[0],y - 4.0, color, true);
            }
            if used.len() > 160 {
                break;
            }
        }
    }

    /// 这个位置的地面多高（从图块里取，没有就当海平面）。
    fn height(&self, tiles: &Tiles, x: f64, z: f64) -> f64 {
        let mut h = BASE;
        for _ in 0..3 {
            match tiles.pick(&self.view, x, z - K * (h - BASE)) {
                Some(p) => h = p.0 as f64,
                None => break,
            }
        }
        h
    }

    fn draw_bar(&mut self, g: &mut Gui, cv: &mut Canvas, tiles: &Tiles) {
        let w = g.size.0;
        cv.fill(0.0, 0.0, w, BAR, 0x9000_0000);
        self.hot.push(([0.0, 0.0, w, BAR], Spot::Wall));
        let r = [5.0, 4.0, 124.0, 18.0];
        let on = self.focus == Some(Field::Search) && self.form.is_none();
        self.search.draw(g, cv, r, on, if self.source.is_some() { "搜索地名、坐标" } else { "搜索路标、坐标" });
        self.hot.push((r, Spot::Field(Field::Search)));
        if on {
            self.field = Some(r);
        }
        for (i, (t, spot, open)) in [("路标", Spot::Points, self.panel == Panel::Points), ("设置", Spot::Settings, self.panel == Panel::Settings)].into_iter().enumerate() {
            let r = [w - 94.0 + 46.0 * i as f32, 3.0, 44.0, 20.0];
            g.button(cv, t, r);
            if open {
                cv.fill(r[0] + 3.0, r[1] + 17.0, r[0] + 41.0, r[1] + 18.0, 0xFFFF_FFFF);
            }
            self.hot.push((r, spot));
        }
        // 鼠标下面是哪
        let ([x, y, z], known) = self.ground(tiles, self.mouse[0], self.mouse[1]);
        let mut parts = vec![format!("X {x}  Z {z}")];
        if let (true, Some((_, kind))) = (known, self.under) {
            parts.push(match &self.source {
                Some(s) => format!("海拔 {:.0} 米", (y - 64) as f64 * s.meters()),
                None => format!("高度 {}", y - 1),
            });
            parts.push(KINDS.get(kind as usize).copied().unwrap_or("").into());
        }
        if let Some(s) = &self.source {
            parts.push(degrees(s.lat_lon(x as f64, z as f64)));
        }
        parts.retain(|p| !p.is_empty());
        if !self.within(x, z) {
            parts = vec![String::new()];
        }
        let room = w - 94.0 - 135.0;
        let mut t = parts.join("  ");
        // 一行放不下：经纬度挪到横条下面
        if g.text_width(&t) > room && parts.len() > 1 && self.source.is_some() {
            let below = parts.pop().unwrap();
            let tw = g.text_width(&below);
            let x = ((w - tw) / 2.0).floor();
            cv.fill(x - 4.0, BAR, x + tw + 4.0, BAR + 13.0, 0x9000_0000);
            g.text(cv, &below, x, BAR + 2.0, 0xFFFF_FFFF, true);
            t = parts.join("  ");
        }
        let tw = g.text_width(&t);
        g.text(cv, &t, (132.0 + (room - tw) / 2.0).floor(), 9.0, 0xFFFF_FFFF, true);
    }

    fn draw_corner(&mut self, g: &mut Gui, cv: &mut Canvas, tiles: &Tiles) {
        let (w, h) = g.size;
        for (i, (t, spot)) in [("+", Spot::ZoomIn), ("-", Spot::ZoomOut), ("", Spot::Home)].into_iter().enumerate() {
            let r = [w - 26.0 - if self.panel == Panel::None { 0.0 } else { PANEL }, h - 90.0 + [0.0, 22.0, 48.0][i], 20.0, 20.0];
            g.button(cv, t, r);
            if spot == Spot::Home {
                arrow(g, cv, (r[0] + 10.0) * cv.scale, (r[1] + 10.0) * cv.scale, 180.0, 1.5);
            }
            self.hot.push((r, spot));
        }
        // 比例尺
        let per = cv.scale as f64 / self.view.zoom; // 一个 GUI 像素多少格
        let (unit, word, far) = match &self.source {
            Some(s) => {
                let m = s.ground_meters(self.view.u, self.view.v);
                if per * m * 90.0 >= 1000.0 { (m / 1000.0, "公里", true) } else { (m, "米", true) }
            }
            None => (1.0, "格", false),
        };
        let most = per * unit * 90.0;
        let ten = 10f64.powf(most.log10().floor());
        let nice = [5.0, 2.0, 1.0].into_iter().map(|n| n * ten).find(|n| *n <= most).unwrap_or(ten);
        let len = (nice / per / unit) as f32;
        let (x, y) = (8.0, h - 12.0);
        cv.fill(x - 1.0, y - 1.0, x + len + 1.0, y + 3.0, 0xA010_1418);
        cv.fill(x, y, x + len, y + 2.0, 0xFFFF_FFFF);
        let mut t = format!("{nice} {word}");
        if far {
            t += &format!("（{}）", distance(nice / unit));
        }
        g.text(cv, &t, x, y - 11.0, 0xFFFF_FFFF, true);
        // 提示、加载情况
        let t = if tiles.missing == 0 {
            "拖动平移 · 滚轮缩放 · 右键查看选项".to_string()
        } else if earth::net::OFFLINE.load(std::sync::atomic::Ordering::Relaxed) {
            "没有网络，没下载过的地方只有大图".into()
        } else {
            "正在加载细节…".into()
        };
        let tw = g.text_width(&t);
        g.text(cv, &t, ((w - tw) / 2.0).floor(), h - 14.0, 0xE0FF_FFFF, true);
    }

    fn draw_results(&mut self, g: &mut Gui, cv: &mut Canvas, points: &Points) {
        if self.focus != Some(Field::Search) || self.form.is_some() || self.search.text().trim().is_empty() {
            return;
        }
        let (x, y, w) = (5.0, 24.0, 195.0);
        let n = self.results.len().max(1);
        cv.fill(x, y, x + w, y + n as f32 * 14.0 + 2.0, 0xF010_1418);
        self.hot.push(([x, y, w, n as f32 * 14.0 + 2.0], Spot::Wall));
        if self.results.is_empty() {
            g.text(cv, "没找到", x + 5.0, y + 4.0, 0xFF9B_A3AE, false);
        }
        for (i, hit) in self.results.iter().enumerate() {
            let r = [x, y + 1.0 + i as f32 * 14.0, w, 14.0];
            if inside(r, g.mouse) {
                cv.fill(r[0] + 1.0, r[1], r[0] + w - 1.0, r[1] + 14.0, 0xFF2D_3A4E);
            }
            let (name, kind) = self.row(hit, &points.list);
            let kw = g.text_width(kind);
            let old = cv.clip(x, r[1], x + w - kw - 10.0, r[1] + 14.0);
            g.text(cv, &name, x + 5.0, r[1] + 3.0, 0xFFFF_FFFF, false);
            cv.unclip(old);
            g.text(cv, kind, x + w - kw - 5.0, r[1] + 3.0, 0xFF9B_A3AE, false);
            self.hot.push((r, Spot::Result(i)));
        }
    }

    fn panel_box(&mut self, g: &mut Gui, cv: &mut Canvas, title: &str) -> Rect {
        let (w, h) = g.size;
        let r = [w - PANEL, BAR, PANEL, h - BAR];
        cv.fill(r[0], r[1], w, h, 0xE010_1418);
        self.hot.push((r, Spot::Wall));
        g.text(cv, title, r[0] + 8.0, r[1] + 7.0, 0xFFFF_FFFF, true);
        [r[0] + 6.0, r[1] + 22.0, PANEL - 12.0, r[3] - 22.0]
    }

    fn draw_points(&mut self, g: &mut Gui, cv: &mut Canvas, points: &Points) {
        let [x, y, w, h] = self.panel_box(g, cv, &format!("路标（{}）", points.list.len()));
        let r = [x, y, w, 20.0];
        g.button(cv, "在我这里新建", r);
        self.hot.push((r, Spot::New));
        let (y, h) = (y + 24.0, h - 28.0);
        let most = (points.list.len() as f32 * ROW - h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, most);
        if points.list.is_empty() {
            g.text(cv, "还没有路标", x + 2.0, y + 4.0, 0xFF9B_A3AE, false);
        }
        let mut order: Vec<usize> = (0..points.list.len()).collect();
        order.sort_by(|&a, &b| (points.list[a].center() - self.me).length().total_cmp(&(points.list[b].center() - self.me).length()));
        let old = cv.clip(x, y, x + w, y + h);
        for (n, i) in order.into_iter().enumerate() {
            let p = &points.list[i];
            let r = [x, y + n as f32 * ROW - self.scroll, w, ROW];
            if r[1] + ROW < y || r[1] > y + h {
                continue;
            }
            // 只有露在外面的部分能点
            let seen = [r[0], r[1].max(y), w, (r[1] + ROW).min(y + h) - r[1].max(y)];
            if inside(seen, g.mouse) {
                cv.fill(x, r[1], x + w, r[1] + ROW, 0xFF2D_3A4E);
            }
            self.hot.push((seen, Spot::Row(i)));
            let a = if p.hidden { 0.4 } else { 1.0 };
            p.draw(g, cv, x + 11.0, r[1] + 11.0, false, if pins::head(&p.icon) > 15 { 0.85 } else { 1.0 }, a);
            let c = if p.hidden { 0xFF80_8080 } else { 0xFFFF_FFFF };
            let clip = cv.clip(x, y, x + w - 32.0, y + h);
            g.text(cv, &p.name, x + 24.0, r[1] + 2.0, c, true);
            cv.unclip(clip);
            g.text(cv, &format!("{} {} {} · {}", p.pos[0], p.pos[1], p.pos[2], distance((p.center() - self.me).length())), x + 24.0, r[1] + 12.0, 0xFF9B_A3AE, false);
            let eye = [x + w - 28.0, seen[1], 28.0, seen[3].min(11.0)];
            let t = if p.hidden { "隐藏" } else { "显示" };
            let tw = g.text_width(t);
            g.text(cv, t, x + w - 4.0 - tw, r[1] + 2.0, if inside(eye, g.mouse) { 0xFFFF_FF55 } else { 0xFF9B_A3AE }, false);
            self.hot.push((eye, Spot::Eye(i)));
        }
        cv.unclip(old);
    }

    fn draw_settings(&mut self, g: &mut Gui, cv: &mut Canvas, c: &Config) {
        let [x, mut y, w, _] = self.panel_box(g, cv, "地图设置");
        let on = |b: bool| if b { "开" } else { "关" };
        let size = Config::SIZES.iter().find(|s| s.0 == c.size).map_or("自定", |s| s.1);
        let zoom = if c.zoom >= 0 { format!("{}×", 1 << c.zoom) } else { format!("1/{}×", 1 << -c.zoom) };
        for (t, v, s) in [
            ("小地图", on(c.minimap).to_string(), Set::Minimap),
            ("小地图大小", size.into(), Set::Size),
            ("小地图缩放", zoom, Set::Zoom),
            ("小地图坐标", on(c.coords).into(), Set::Coords),
            ("小地图边框", ["无", "经典", "像素"][c.frame.min(2) as usize].into(), Set::Frame),
            ("世界里显示路标", on(c.pins).into(), Set::Pins),
            ("地名", on(c.places).into(), Set::Places),
            ("自动标记死亡点", on(c.deaths).into(), Set::Deaths),
        ] {
            let r = [x, y, w, 20.0];
            g.button(cv, &format!("{t}：{v}"), r);
            self.hot.push((r, Spot::Set(s)));
            y += 23.0;
        }
        for t in self.credits() {
            g.text(cv, t, x, y + 4.0, 0xFF6C_747E, false);
            y += 10.0;
        }
    }

    fn items(&self) -> Vec<(&'static str, Do)> {
        let Some(m) = &self.menu else { return Vec::new() };
        let mut v = Vec::new();
        if self.creative {
            v.push(("传送到这里", Do::Go));
        }
        match m.point {
            Some(_) => v.extend([("编辑路标", Do::Edit), ("复制坐标", Do::Copy), ("删除路标", Do::Delete)]),
            None => v.extend([("在这里加路标", Do::Add), ("复制坐标", Do::Copy)]),
        }
        v
    }

    fn draw_menu(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let items = self.items();
        let Some(m) = &self.menu else { return };
        let (w, h) = (92.0, items.len() as f32 * 15.0 + 2.0);
        let (x, y) = (m.at.0.min(g.size.0 - w - 2.0).floor(), m.at.1.min(g.size.1 - h - 2.0).floor());
        cv.fill(x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0, 0xFF3A_4048);
        cv.fill(x, y, x + w, y + h, 0xF010_1418);
        self.hot.push(([x, y, w, h], Spot::Wall));
        for (i, (t, d)) in items.into_iter().enumerate() {
            let r = [x + 1.0, y + 1.0 + i as f32 * 15.0, w - 2.0, 15.0];
            if inside(r, g.mouse) {
                cv.fill(r[0], r[1], r[0] + r[2], r[1] + r[3], 0xFF2D_3A4E);
            }
            g.text(cv, t, x + 6.0, r[1] + 4.0, 0xFFFF_FFFF, false);
            self.hot.push((r, Spot::Item(d)));
        }
    }

    fn draw_form(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let Some(f) = &mut self.form else { return };
        let (sw, sh) = g.size;
        cv.fill(0.0, 0.0, sw, sh, 0x8000_0000);
        self.hot.push(([0.0, 0.0, sw, sh], Spot::Wall));
        let (w, h) = (250.0, 176.0);
        let (x, y) = (((sw - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
        cv.fill(x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0, 0xFF3A_4048);
        cv.fill(x, y, x + w, y + h, 0xFF16_1B20);
        g.text(cv, if f.index.is_some() { "编辑路标" } else { "新路标" }, x + 8.0, y + 8.0, 0xFFFF_FFFF, true);
        let mut put = |g: &mut Gui, cv: &mut Canvas, e: &mut Edit, r: Rect, id: Field, hint: &str| {
            let on = self.focus == Some(id);
            e.draw(g, cv, r, on, hint);
            self.hot.push((r, Spot::Field(id)));
            if on {
                self.field = Some(r);
            }
        };
        put(g, cv, &mut f.name, [x + 8.0, y + 22.0, w - 16.0, 18.0], Field::Name, "名字");
        for (i, (id, t)) in [(Field::X, "X"), (Field::Y, "Y"), (Field::Z, "Z")].into_iter().enumerate() {
            let x = x + 8.0 + i as f32 * 79.0;
            g.text(cv, t, x, y + 51.0, 0xFF9B_A3AE, true);
            put(g, cv, &mut f.xyz[i], [x + 10.0, y + 46.0, 66.0, 18.0], id, "");
        }
        let death = f.icon == pins::DEATH;
        for (i, (icon, name)) in pins::ICONS.iter().enumerate().filter(|_| !death) {
            let r = [x + 8.0 + i as f32 * 21.3, y + 72.0, 20.0, 20.0];
            let (on, over) = (f.icon == *icon, inside(r, g.mouse));
            cv.fill(r[0], r[1], r[0] + 20.0, r[1] + 20.0, if on { 0xFFFF_FFFF } else if over { 0xFF80_8890 } else { 0xFF3A_4048 });
            cv.fill(r[0] + 1.0, r[1] + 1.0, r[0] + 19.0, r[1] + 19.0, 0xFF24_292F);
            match g.tex(&format!("map/icon/{icon}")) {
                Some(t) if !icon.is_empty() => cv.blit(t, r[0] + ((20.0 - t.w as f32) / 2.0).floor(), r[1] + ((20.0 - t.h as f32) / 2.0).floor(), t.w as f32, t.h as f32),
                _ => {
                    let tw = g.text_width(name);
                    g.text(cv, name, r[0] + ((21.0 - tw) / 2.0).floor(), r[1] + 6.0, 0xFF9B_A3AE, false);
                }
            }
            self.hot.push((r, Spot::Icon(i)));
        }
        for (i, &c) in COLORS.iter().enumerate().filter(|_| !death) {
            let r = [x + 8.0 + (i % 8) as f32 * 29.4, y + 98.0 + (i / 8) as f32 * 18.0, 28.0, 16.0];
            cv.fill(r[0], r[1], r[0] + r[2], r[1] + r[3], if f.color == c { 0xFFFF_FFFF } else { 0xFF10_1418 });
            cv.fill(r[0] + 2.0, r[1] + 2.0, r[0] + r[2] - 2.0, r[1] + r[3] - 2.0, 0xFF00_0000 | c);
            self.hot.push((r, Spot::Color(c)));
        }
        let buttons: &[(&str, Spot)] = if f.index.is_some() { &[("完成", Spot::Done), ("删除", Spot::Delete), ("取消", Spot::Cancel)] } else { &[("完成", Spot::Done), ("取消", Spot::Cancel)] };
        let bw = (w - 16.0 - 4.0 * (buttons.len() - 1) as f32) / buttons.len() as f32;
        for (i, (t, s)) in buttons.iter().enumerate() {
            let r = [(x + 8.0 + i as f32 * (bw + 4.0)).floor(), y + h - 28.0, bw.floor(), 20.0];
            g.button(cv, t, r);
            self.hot.push((r, *s));
        }
    }

    /// 悬停提示。
    fn draw_hint(&self, g: &mut Gui, cv: &mut Canvas, points: &Points) {
        let t = match self.spot(g) {
            Some(Spot::ZoomIn) => "放大".to_string(),
            Some(Spot::ZoomOut) => "缩小".into(),
            Some(Spot::Home) => "回到自己".into(),
            Some(Spot::Icon(i)) => pins::ICONS[i].1.into(),
            Some(Spot::Eye(i)) => if points.list[i].hidden { "点一下显示" } else { "点一下隐藏" }.into(),
            Some(Spot::Pin(i)) if self.menu.is_none() && self.drag.is_none() => {
                let p = &points.list[i];
                format!("{} {} {} · {}", p.pos[0], p.pos[1], p.pos[2], distance((p.center() - self.me).length()))
            }
            _ => return,
        };
        let tw = g.text_width(&t);
        let x = (g.mouse.0 + 10.0).min(g.size.0 - tw - 8.0).floor();
        let y = (g.mouse.1 - 14.0).max(2.0).floor();
        cv.fill(x - 3.0, y - 3.0, x + tw + 3.0, y + 11.0, 0xF010_1418);
        g.text(cv, &t, x, y, 0xFFFF_FFFF, false);
    }

    // ---------- 操作 ----------

    fn spot(&self, g: &Gui) -> Option<Spot> {
        self.hot.iter().rev().find(|h| inside(h.0, g.mouse)).map(|h| h.1)
    }

    /// 鼠标移到能点的东西上（换手形）。
    pub fn pointing(&self, g: &Gui) -> bool {
        !matches!(self.spot(g), None | Some(Spot::Wall | Spot::Field(_)))
    }

    fn edit(&mut self) -> Option<&mut Edit> {
        match (self.focus?, &mut self.form) {
            (Field::Search, _) => Some(&mut self.search),
            (f, Some(form)) => Some(match f {
                Field::X => &mut form.xyz[0],
                Field::Y => &mut form.xyz[1],
                Field::Z => &mut form.xyz[2],
                _ => &mut form.name,
            }),
            _ => None,
        }
    }

    fn searched(&mut self, points: &Points) {
        self.results = places::search(&self.search.text(), &points.list, self.source.as_deref(), 8);
    }

    pub fn input(&mut self, g: &mut Gui, map: &mut super::Parts, e: In) -> Vec<Cmd> {
        let points = &mut *map.points;
        match e {
            In::Move => {
                let now = [g.mouse.0 * g.scale as f32, g.mouse.1 * g.scale as f32];
                if let Some((from, moved)) = &mut self.drag {
                    *moved += (now[0] - from[0]).abs() + (now[1] - from[1]).abs();
                    let (a, b) = (self.view.to_map(from[0], from[1]), self.view.to_map(now[0], now[1]));
                    if *moved > 3.0 {
                        (self.view.u, self.view.v) = (self.view.u + a[0] - b[0], self.view.v + a[1] - b[1]);
                        (self.pin, self.goal) = (None, None);
                    }
                    *from = now;
                }
                self.mouse = now;
            }
            In::Down(0) => self.click(g, points, map.config),
            In::Down(1) if self.form.is_none() => {
                self.focus = None;
                self.menu = None;
                match self.spot(g) {
                    Some(Spot::Pin(i) | Spot::Row(i)) => self.menu = Some(Menu { at: g.mouse, point: Some(i), pos: points.list[i].pos, known: true }),
                    None => {
                        if let Some(t) = map.tiles {
                            let (pos, known) = self.ground(t, self.mouse[0], self.mouse[1]);
                            if self.within(pos[0], pos[2]) {
                                self.menu = Some(Menu { at: g.mouse, point: None, pos, known });
                            }
                        }
                    }
                    _ => {}
                }
            }
            In::Down(2) if self.form.is_none() && self.spot(g).is_none() => self.drag = Some((self.mouse, 0.0)),
            In::Up => self.drag = None,
            In::Wheel(n) if self.form.is_none() => {
                let on_panel = self.panel == Panel::Points && g.mouse.0 > g.size.0 - PANEL && g.mouse.1 > BAR;
                if on_panel {
                    self.scroll -= n as f32 * ROW;
                } else {
                    self.menu = None;
                    self.zoom_at(n, Some(self.mouse));
                }
            }
            In::Key { code, text, shift, ctrl, paste } => self.key(g, points, map.config, code, text, shift, ctrl, paste),
            In::Commit(t) => {
                if let Some(e) = self.edit() {
                    e.insert(t);
                    self.searched(points);
                }
            }
            In::Preedit(t) => {
                if let Some(e) = self.edit() {
                    e.preedit = t.into();
                }
            }
            _ => {}
        }
        std::mem::take(&mut self.cmds)
    }

    #[allow(clippy::too_many_arguments)]
    fn key(&mut self, g: &mut Gui, points: &mut Points, config: &mut Config, code: KeyCode, text: Option<&str>, shift: bool, ctrl: bool, paste: &mut dyn FnMut() -> Option<String>) {
        match code {
            KeyCode::Escape => {
                if self.form.take().is_some() || self.focus.is_some() {
                    self.focus = None;
                } else if self.menu.take().is_some() {
                } else if self.panel != Panel::None {
                    self.panel = Panel::None;
                } else {
                    self.cmds.push(Cmd::Close);
                }
            }
            KeyCode::Enter | KeyCode::NumpadEnter if self.form.is_some() => self.act(g, points, config, Spot::Done),
            KeyCode::Enter | KeyCode::NumpadEnter if self.focus == Some(Field::Search) => self.act(g, points, config, Spot::Result(0)),
            KeyCode::Tab if self.form.is_some() => {
                let all = [Field::Name, Field::X, Field::Y, Field::Z];
                let i = all.iter().position(|f| Some(*f) == self.focus).map_or(0, |i| (i + if shift { 3 } else { 1 }) % 4);
                self.focus = Some(all[i]);
            }
            _ if self.focus.is_some() => {
                let Some(e) = self.edit() else { return };
                let r = e.key(code, text, shift, ctrl, paste);
                if let Reply::Copy(s) | Reply::Cut(s) = r
                    && !s.is_empty()
                {
                    self.cmds.push(Cmd::Copy(s));
                }
                if self.focus == Some(Field::Search) {
                    self.searched(points);
                }
            }
            KeyCode::Equal | KeyCode::NumpadAdd => self.zoom_at(2.0, None),
            KeyCode::Minus | KeyCode::NumpadSubtract => self.zoom_at(-2.0, None),
            KeyCode::KeyF if ctrl => self.focus = Some(Field::Search),
            _ => {}
        }
    }

    fn click(&mut self, g: &mut Gui, points: &mut Points, config: &mut Config) {
        let spot = self.spot(g);
        let was = self.menu.is_some();
        if !matches!(spot, Some(Spot::Item(_))) {
            self.menu = None;
        }
        if !matches!(spot, Some(Spot::Field(_) | Spot::Result(_))) && self.form.is_none() {
            self.focus = None;
        }
        match spot {
            None if !was => self.drag = Some((self.mouse, 0.0)),
            None | Some(Spot::Wall) => {}
            Some(Spot::Field(f)) => {
                self.focus = Some(f);
                let x = self.hot.iter().rev().find(|h| h.1 == Spot::Field(f)).map_or(0.0, |h| h.0[0]);
                if let Some(e) = self.edit() {
                    e.click(g, g.mouse.0 - x - 4.0, false);
                    e.focus();
                }
            }
            Some(s) => {
                self.cmds.push(Cmd::Click);
                self.act(g, points, config, s);
            }
        }
    }

    fn act(&mut self, g: &mut Gui, points: &mut Points, config: &mut Config, s: Spot) {
        match s {
            Spot::Points | Spot::Settings => {
                let p = if s == Spot::Points { Panel::Points } else { Panel::Settings };
                self.panel = if self.panel == p { Panel::None } else { p };
            }
            Spot::ZoomIn => self.zoom_at(3.0, None),
            Spot::ZoomOut => self.zoom_at(-3.0, None),
            Spot::Home => {
                let near = g.size.0 as f64 * g.scale as f64 / 500.0;
                let z = (self.target < 0.25).then_some(near);
                self.fly(self.me.x, Some(self.me.y), self.me.z, z);
            }
            Spot::Pin(i) | Spot::Row(i) => {
                let Some(p) = points.list.get(i) else { return };
                let c = p.center();
                self.fly(c.x, Some(c.y), c.z, (self.target < 0.25).then_some(1.0));
            }
            Spot::Eye(i) => {
                points.list[i].hidden ^= true;
                self.changed = true;
            }
            Spot::New => self.new_point(points, self.me.floor().as_ivec3().to_array(), ""),
            Spot::Result(i) => {
                let Some(hit) = self.results.get(i).cloned() else { return };
                self.focus = None;
                let to = |s: &Self, a, b| s.source.as_ref().map_or((b, a), |s| s.block_of(a, b));
                match hit {
                    Hit::Point(i) => return self.act(g, points, config, Spot::Row(i)),
                    Hit::Block(x, z) => self.fly(x, None, z, Some(self.target.max(0.5))),
                    Hit::Degrees(a, b) => {
                        let (x, z) = to(self, a, b);
                        self.fly(x, None, z, Some(self.target.max(0.02)));
                    }
                    Hit::Place(i) => {
                        let Some((lat, lon, kind, rank)) = self.source.as_ref().and_then(|s| s.places().get(i)).map(|p| (p.lat, p.lon, p.kind, p.rank)) else { return };
                        let (x, z) = to(self, lat, lon);
                        // 让它正好看得全：大洋看一大片，城市看近一点
                        let size = self.edges().map_or(1.0, |e| e[2] - e[0]);
                        let z0 = match kind {
                            PlaceKind::Metropolis | PlaceKind::City | PlaceKind::Peak => 10.0,
                            _ => (rank + 2.0).clamp(2.0, 8.0),
                        };
                        self.fly(x, None, z, Some(256.0 * g.scale as f64 * (z0 as f64).exp2() / size));
                    }
                }
            }
            Spot::Item(d) => {
                let Some(m) = self.menu.take() else { return };
                let [x, y, z] = m.pos;
                match d {
                    Do::Go if self.creative => self.cmds.push(Cmd::Teleport(x as f64 + 0.5, m.point.map(|_| y as f64), z as f64 + 0.5)),
                    Do::Go => {}
                    Do::Add => self.new_point(points, if m.known { m.pos } else { [x, 64, z] }, ""),
                    Do::Copy => self.cmds.push(Cmd::Copy(if m.known { format!("{x} {y} {z}") } else { format!("{x} {z}") })),
                    Do::Edit => {
                        if let Some(i) = m.point {
                            self.edit_point(points, i);
                        }
                    }
                    Do::Delete => {
                        if let Some(i) = m.point.filter(|i| *i < points.list.len()) {
                            points.list.remove(i);
                            self.changed = true;
                        }
                    }
                }
            }
            Spot::Set(s) => {
                match s {
                    Set::Minimap => config.minimap ^= true,
                    Set::Size => {
                        let i = Config::SIZES.iter().position(|s| s.0 == config.size).map_or(1, |i| (i + 1) % 4);
                        config.size = Config::SIZES[i].0;
                    }
                    Set::Zoom => {
                        config.zoom = if config.zoom >= *Config::ZOOMS.end() { *Config::ZOOMS.start() } else { config.zoom + 1 };
                    }
                    Set::Coords => config.coords ^= true,
                    Set::Frame => config.frame = (config.frame + 1) % 3,
                    Set::Pins => config.pins ^= true,
                    Set::Places => config.places ^= true,
                    Set::Deaths => config.deaths ^= true,
                }
                self.cmds.push(Cmd::SaveOptions);
            }
            Spot::Icon(i) => {
                if let Some(f) = &mut self.form {
                    f.icon = pins::ICONS[i].0.into();
                }
            }
            Spot::Color(c) => {
                if let Some(f) = &mut self.form {
                    f.color = c;
                }
            }
            Spot::Done => {
                let Some(f) = &self.form else { return };
                let v: Vec<Option<i32>> = f.xyz.iter().map(|e| e.text().trim().parse().ok()).collect();
                // 坐标写错了：光标跳过去，不关
                if let Some(i) = v.iter().position(|v| v.is_none()) {
                    self.focus = Some([Field::X, Field::Y, Field::Z][i]);
                    return;
                }
                let f = self.form.take().unwrap();
                let name = f.name.text().trim().to_string();
                let name = match pins::ICONS.iter().find(|i| i.0 == f.icon && !i.0.is_empty()) {
                    _ if !name.is_empty() => name,
                    Some(i) => i.1.into(),
                    None => format!("路标 {}", points.list.len() + 1),
                };
                let old = f.index.and_then(|i| points.list.get(i));
                let p = Point { name, pos: [0, 1, 2].map(|i| v[i].unwrap()), icon: f.icon, color: f.color, hidden: old.is_some_and(|p| p.hidden) };
                match f.index.filter(|i| *i < points.list.len()) {
                    Some(i) => points.list[i] = p,
                    None => points.list.push(p),
                }
                (self.changed, self.focus) = (true, None);
            }
            Spot::Cancel => (self.form, self.focus) = (None, None),
            Spot::Delete => {
                if let Some(i) = self.form.take().and_then(|f| f.index).filter(|i| *i < points.list.len()) {
                    points.list.remove(i);
                    self.changed = true;
                }
                self.focus = None;
            }
            Spot::Wall | Spot::Field(_) => {}
        }
    }
}
