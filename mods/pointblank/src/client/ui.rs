//! 枪的两个界面：改枪（AttachmentManagerScreen）和武器打印机（CraftingScreen），以及手里有枪时快捷栏旁边的弹药数、
//! 标枪的瞄准镜画面、配方查看里打印机的那一类。立体的枪画在界面下面那层，别的画在它上面。

use glam::{EulerRot, IVec3, Mat4, Quat, Vec3, Vec4};
use modapi::building::sim::level::slot_count;
use modapi::trees::{BlockKind as Kind, kind};
use modapi::client::key::{KeyInput, Mods};
use modapi::client::models::{ModelCanvas, QuadVertex};
use modapi::client::recipe_view::{Category, Entry, Part, RecipeSlot, Role};
use modapi::client::screen::{InventoryKey, Screen, ScreenCtx, Screens};
use modapi::client::{GuiGraphics, KeyMapping};
use modapi::{BlockId, PlayerItems, Stack, reg, rules};
use std::collections::{BTreeSet, HashMap};

use super::app::Shared;
use super::look::{self, Layer, Paint, assemble, vert};
use super::pen::{Canvas, Edit, Gui, Pen, Spot, Tex};
use super::printer::{At, Printers};
use super::{Guns, view};
use crate::bench::{category, enough, find, item_of, stands, takes};
use crate::data::{Ctx, data, def, full, short};
use crate::items::PRINTER;
use crate::net::Ask;
use crate::stack::{self, Build};

/// 界面用的那份物品栏，和枪的时刻（毫秒）。
pub struct Snap {
    pub items: PlayerItems,
    pub now: f64,
}

impl Default for Snap {
    fn default() -> Self {
        Self { items: PlayerItems::new(&[const { None }; 36], None, 0), now: 0.0 }
    }
}

/// 界面上发生的一件事。
pub enum In {
    /// 鼠标动了（每帧也来一次）。
    Move,
    /// 0 左、1 右、2 中；真 = 按着 Shift。
    Down(u16, bool),
    Up(u16),
    Wheel(f32),
    /// 按键，和按下那时剪贴板里的字（只有 Ctrl+V 时有）。
    Key(KeyInput, Option<String>),
    Text(String),
    Preedit(String),
}

/// 界面处理完要外面做的。
#[derive(Debug, PartialEq)]
pub enum Out {
    Sound(&'static str),
    Copy(String),
    Close,
    Send(Ask),
    /// 哪台打印机开始、停下。
    Craft(IVec3, bool),
}

const ATTACHMENTS: Tex = Tex("pointblank:textures/gui/attachments4.png", 256, 256);
const CRAFT: Tex = Tex("pointblank:textures/gui/craftnew.png", 328, 328);
const BUTTONS: Tex = Tex("pointblank:textures/gui/buttons.png", 256, 256);
const AMMO: Tex = Tex("pointblank:textures/gui/ammo.png", 256, 256);
const BLUEPRINT: &str = "pointblank:textures/gui/blueprint-background-2.png";
const GLOW: &str = "pointblank:textures/gui/glow_outline.png";

/// 界面坐标 → 裁剪坐标；z 越大越靠前。
pub fn flat((w, h): (f32, f32)) -> Mat4 {
    Mat4::from_cols(Vec4::new(2.0 / w, 0.0, 0.0, 0.0), Vec4::new(0.0, -2.0 / h, 0.0, 0.0), Vec4::new(0.0, 0.0, 1.0 / 4000.0, 0.0), Vec4::new(-1.0, 1.0, 0.5, 1.0))
}

/// 一块矩形（x0, y0, x1, y1），上下可以不同颜色。
fn quad([x0, y0, x1, y1]: [f32; 4], [u0, v0, u1, v1]: [f32; 4], size: (f32, f32), top: [f32; 4], bottom: [f32; 4]) -> [QuadVertex; 4] {
    let at = |x: f32, y: f32, u, v, c| vert(Vec4::new(x * 2.0 / size.0 - 1.0, 1.0 - y * 2.0 / size.1, 0.5, 1.0), [u, v], c, false);
    [at(x0, y0, u0, v0, top), at(x0, y1, u0, v1, bottom), at(x1, y1, u1, v1, bottom), at(x1, y0, u1, v0, top)]
}

const ALL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const WHITE: [f32; 4] = [1.0; 4];

/// 界面后面压暗（renderBackground 的渐变）。画面是线性混合的，透明度换算过。
fn darken(paint: &mut Paint, size: (f32, f32)) {
    let c = |a: f32| [0.04, 0.04, 0.04, 1.0 - (1.0 - a).powf(2.2)];
    paint.back(look::white(), false, &quad([0.0, 0.0, size.0, size.1], ALL, size, c(0.753), c(0.816)));
}

/// 界面里摆一件立体的东西；hot 选出要标绿的。
fn show(paint: &mut Paint, s: &Stack, root: Mat4, hot: Option<&dyn Fn(&str) -> bool>) {
    let Some(l) = def(s.id).and_then(|d| look::look(&d.name)) else { return };
    let b = stack::build(s);
    let rest = l.rest.clone();
    let pieces = assemble(&b, l, rest);
    let root = root * view::display(s.id, "ground", false) * Mat4::from_translation(look::CENTER);
    look::whole(paint, Layer::Panel, &pieces, &Ctx::of(&b), &root, [1.0, 1.0], hot);
}

fn spin(pitch: f32, yaw: f32) -> Mat4 {
    Mat4::from_quat(Quat::from_euler(EulerRot::XYZ, pitch.to_radians(), yaw.to_radians(), 0.0))
}

// ---- 改枪 ----

/// 一列：一件能装东西的东西，下面是它的配件格。
struct Col {
    /// "/" 或 "//配件/配件"。
    path: String,
    head: Stack,
    /// 每格里的配件：(类别, 东西, 它自己那一列)。
    cells: Vec<Option<(String, Stack, Option<usize>)>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hover {
    Inv(usize),
    Head(usize),
    Cell(usize, usize),
}

#[derive(Default)]
pub struct Parts {
    /// 每件东西上，哪个类别放在第几格。
    places: HashMap<String, Vec<Option<String>>>,
    kinds: HashMap<BlockId, Vec<String>>,
    at: [f32; 2],
    turn: [f32; 2],
    zoom: f32,
    drag: Option<(u16, f32, f32)>,
    /// 刚装上、拆下的：(名字, 什么时候)，闪几下。
    blink: Vec<(&'static str, f64)>,
    /// 刚点过哪件东西上的第几格，那时它装着什么。
    asked: Option<(String, usize, Vec<BlockId>)>,
}

impl Parts {
    pub fn new() -> Self {
        Self { zoom: 1.0, ..Self::default() }
    }

    pub fn frame(&mut self, inv: &PlayerItems, now: f64, out: &mut Vec<Out>) {
        self.settle(inv, now, out);
        self.blink.retain(|b| now - b.1 < 750.0);
        if !inv.selected_stack().is_some_and(|s| stands(&s)) {
            out.push(Out::Close);
        }
    }

    /// 能装哪几类。
    fn kinds(&mut self, b: &Build) -> Vec<String> {
        self.kinds
            .entry(b.id)
            .or_insert_with(|| {
                let set: BTreeSet<&str> = data().defs.iter().filter(|d| d.part.is_some() && b.fits(d)).filter_map(|d| category(d.id)).collect();
                set.into_iter().map(String::from).collect()
            })
            .clone()
    }

    fn cols(&mut self, s: &Stack) -> Vec<Col> {
        fn go(me: &mut Parts, b: &Build, path: String, out: &mut Vec<Col>) -> Option<usize> {
            let kinds = me.kinds(b);
            if kinds.is_empty() || out.len() >= 10 {
                return None;
            }
            let n = kinds.len().min(if out.is_empty() { 11 } else { 6 });
            let have: Vec<&str> = b.parts.iter().filter_map(|p| category(p.id)).collect();
            let map = me.places.entry(path.clone()).or_default();
            map.resize(n, None);
            map.iter_mut().filter(|c| c.as_ref().is_some_and(|c| !have.contains(&c.as_str()))).for_each(|c| *c = None);
            for h in have {
                if !map.iter().flatten().any(|c| c == h) {
                    let i = kinds.iter().position(|k| k == h).filter(|&i| i < n && map[i].is_none()).or(map.iter().position(|c| c.is_none()));
                    if let Some(i) = i {
                        map[i] = Some(h.to_string());
                    }
                }
            }
            let map = map.clone();
            let me_at = out.len();
            out.push(Col { head: item_of(b), cells: Vec::new(), path: path.clone() });
            for c in map {
                let cell = c.and_then(|c| {
                    let p = b.parts.iter().find(|p| category(p.id) == Some(&c))?;
                    let child = go(me, p, format!("{}/{}", if path == "/" { "/" } else { &path }, p.name()), out);
                    Some((c, item_of(p), child))
                });
                out[me_at].cells.push(cell);
            }
            Some(me_at)
        }
        let mut out = Vec::new();
        if stands(s) {
            go(self, &stack::build(s), "/".into(), &mut out);
        }
        out
    }

    fn corner(g: Spot) -> [f32; 2] {
        [((g.size.0 - 370.0) / 2.0).floor(), ((g.size.1 - 250.0) / 2.0).floor()]
    }

    fn inv_at(i: usize) -> [f32; 2] {
        if i < 9 { [105.0 + i as f32 * 18.0, 220.0] } else { [105.0 + (i % 9) as f32 * 18.0, 162.0 + (i / 9 - 1) as f32 * 18.0] }
    }

    fn cell_at(c: usize, i: usize) -> [f32; 2] {
        [6.0 + c as f32 * 22.0, 11.0 + (i + 1) as f32 * 18.0]
    }

    fn hover(g: Spot, cols: &[Col]) -> Option<Hover> {
        let [l, t] = Self::corner(g);
        let (x, y) = (g.mouse.0 - l, g.mouse.1 - t);
        let on = |[sx, sy]: [f32; 2]| x >= sx - 1.0 && y >= sy - 1.0 && x < sx + 17.0 && y < sy + 17.0;
        if let Some(i) = (0..36).find(|&i| on(Self::inv_at(i))) {
            return Some(Hover::Inv(i));
        }
        cols.iter().enumerate().find_map(|(c, col)| {
            let cell = (0..col.cells.len()).find(|&i| on(Self::cell_at(c, i))).map(|i| Hover::Cell(c, i));
            cell.or(on([6.0 + c as f32 * 22.0, 9.0]).then_some(Hover::Head(c)))
        })
    }

    /// 鼠标在空地方（拖着转、挪枪），不在背包和配件列上。
    fn open_air(g: Spot, cols: &[Col]) -> bool {
        let [l, t] = Self::corner(g);
        let (x, y) = (g.mouse.0 - l, g.mouse.1 - t);
        let bag = (97.0..=273.0).contains(&x) && (154.0..=244.0).contains(&y);
        let list = cols.iter().enumerate().any(|(i, c)| {
            let x0 = 5.0 + i as f32 * 22.0;
            (x0..=x0 + 22.0).contains(&x) && y >= 8.0 && y < 10.0 + (c.cells.len() + 1) as f32 * 18.0
        });
        !bag && !list
    }

    fn accepts(root: &Build, col: &Col, id: BlockId) -> bool {
        find(root, &col.path).is_some_and(|h| takes(h, id))
    }

    /// `path` 那件东西上现在装着的。
    fn parts_at(inv: &PlayerItems, path: &str) -> Vec<BlockId> {
        let b = inv.selected_stack().filter(stands).map(|s| stack::build(&s));
        b.and_then(|b| Some(find(&b, path)?.parts.iter().map(|p| p.id).collect())).unwrap_or_default()
    }

    /// 要改 `path` 那件东西的第 `i` 格了，记下现在的样子。
    fn ask(&mut self, inv: &PlayerItems, path: &str, i: usize) {
        self.asked = Some((path.into(), i, Self::parts_at(inv, path)));
    }

    /// 刚点过的那件东西上少了什么、多了什么（服务端改好了）：闪一下、响一声，新装的记在点的那格。
    fn settle(&mut self, inv: &PlayerItems, now: f64, out: &mut Vec<Out>) {
        let Some((path, i, was)) = self.asked.take() else { return };
        let is = Self::parts_at(inv, &path);
        if is == was {
            self.asked = Some((path, i, was));
            return;
        }
        for id in was.iter().filter(|p| !is.contains(p)) {
            self.blink.push((short_name(*id), now));
            out.push(Out::Sound("attachment_removed"));
        }
        for id in is.iter().filter(|p| !was.contains(p)) {
            if let Some(c) = self.places.get_mut(&path).and_then(|m| m.get_mut(i)) {
                *c = category(*id).map(String::from);
            }
            self.blink.push((short_name(*id), now));
            out.push(Out::Sound("attachment_added"));
        }
    }

    pub fn input(&mut self, g: Spot, inv: &PlayerItems, e: In, now: f64, out: &mut Vec<Out>) {
        self.settle(inv, now, out);
        let selected = inv.selected;
        let Some(held) = inv.selected_stack() else { return };
        let cols = self.cols(&held);
        let (mx, my) = g.mouse;
        match e {
            In::Wheel(y) if Self::open_air(g, &cols) => self.zoom = (self.zoom + y.signum() * 0.1).clamp(0.5, 2.0),
            In::Down(b @ (0 | 1), _) if Self::open_air(g, &cols) => self.drag = Some((b, mx, my)),
            In::Up(b) if self.drag.is_some_and(|d| d.0 == b) => {
                let ([dx, dy], (b, ..)) = (self.moved(g), self.drag.take().unwrap());
                let v = if b == 0 { &mut self.turn } else { &mut self.at };
                *v = [v[0] + dx, v[1] + dy];
            }
            In::Down(b @ (0 | 1), shift) => {
                let Some(h) = Self::hover(g, &cols) else { return };
                let root = stack::build(&held);
                match h {
                    Hover::Inv(i) if i == selected => {}
                    Hover::Inv(i) if shift => {
                        let Some(s) = inv.slots[i].clone() else { return };
                        let fit = |col: &Col| col.cells.iter().position(|x| x.is_none()).filter(|_| Self::accepts(&root, col, s.id));
                        if let Some((k, path)) = cols.iter().find_map(|col| Some((fit(col)?, &col.path))) {
                            self.ask(inv, path, k);
                            out.push(Out::Send(Ask::PartQuick { from: i as u8, path: path.clone() }));
                        }
                    }
                    Hover::Inv(i) => out.push(Out::Send(Ask::Click { slot: i as u8, right: b == 1, swap: None })),
                    Hover::Cell(c, i) => {
                        let (path, at) = (&cols[c].path, cols[c].cells[i].as_ref().map(|x| x.0.clone()));
                        self.ask(inv, path, i);
                        out.push(Out::Send(Ask::Part { path: path.clone(), at, shift }));
                    }
                    Hover::Head(_) => {}
                }
            }
            In::Key(k, _) => {
                // 数字键：和快捷栏那格对调；1 的键码是 30
                let n = (30..39).contains(&k.key).then(|| (k.key - 30) as usize);
                if let (Some(n), Some(Hover::Inv(i))) = (n, Self::hover(g, &cols))
                    && n != selected
                    && i != selected
                {
                    out.push(Out::Send(Ask::Click { slot: i as u8, right: false, swap: Some(n as u8) }));
                }
            }
            _ => {}
        }
    }

    fn moved(&self, g: Spot) -> [f32; 2] {
        match self.drag {
            Some((0, x, y)) => [g.mouse.0 - x, -(g.mouse.1 - y)],
            Some((_, x, y)) => [g.mouse.0 - x, g.mouse.1 - y],
            None => [0.0; 2],
        }
    }

    pub fn draw_model(&mut self, g: Spot, inv: &PlayerItems, paint: &mut Paint, size: (f32, f32), now: f64) {
        darken(paint, size);
        paint.back(look::texture(BLUEPRINT), true, &quad([0.0, 0.0, size.0, size.1], ALL, size, WHITE, WHITE));
        let Some(s) = inv.selected_stack() else { return };
        let (mut at, mut turn) = (self.at, self.turn);
        let d = self.moved(g);
        let v = if self.drag.is_some_and(|d| d.0 == 0) { &mut turn } else { &mut at };
        *v = [v[0] + d[0], v[1] + d[1]];
        let root = Mat4::from_translation(Vec3::new((g.size.0 / 2.0).floor() + 5.0 + at[0], (g.size.1 / 2.0).floor() - 30.0 + at[1], 180.0))
            * spin(turn[1] - 30.0, turn[0] + 150.0)
            * Mat4::from_scale(Vec3::splat(self.zoom))
            * Mat4::from_rotation_y(-90f32.to_radians())
            * Mat4::from_scale(Vec3::new(100.0, -100.0, 100.0));
        let cols = self.cols(&s);
        // 指着配件格标那一件；指着列头连它上面的一起标
        let (hot, all) = match Self::hover(g, &cols) {
            Some(Hover::Cell(c, i)) => (cols[c].cells[i].as_ref().map(|x| format!("{}/{}", if cols[c].path == "/" { "/" } else { &cols[c].path }, x.1.name())), false),
            Some(Hover::Head(c)) => (Some(cols[c].path.trim_end_matches('/').to_string()), true),
            _ => (None, false),
        };
        let blink = self.blink.first().copied();
        let lit = |p: &str| match blink {
            Some((n, t)) if p.ends_with(&format!("/{n}")) => ((now - t) / 150.0) as i64 % 2 == 0,
            _ => hot.as_ref().is_some_and(|h| p == h || all && p.starts_with(h.as_str())),
        };
        show(paint, &s, root, Some(&lit));
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &PlayerItems) {
        let Some(held) = inv.selected_stack() else { return };
        let cols = self.cols(&held);
        let root = stack::build(&held);
        let hover = Self::hover(g.spot(), &cols);
        let [l, t] = Self::corner(g.spot());
        let sub = |cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, u: f32, v: f32| cv.blit(ATTACHMENTS, x, y, w, h, u, v, 0xFFFF_FFFF);
        sub(cv, l + 97.0, t + 154.0, 176.0, 90.0, 0.0, 0.0);
        if let Some(Hover::Cell(c, i)) = hover
            && let Some((_, _, Some(k))) = &cols[c].cells[i]
        {
            let (x, y, w, h) = (l + 5.0 + *k as f32 * 22.0 - 2.0, t + 6.0, 22.0, 24.0 + 18.0 * cols[*k].cells.len() as f32);
            let color = 0xC0C0_C0FF;
            cv.fill(x, y, x + w, y + 1.0, color);
            cv.fill(x, y + h - 1.0, x + w, y + h, color);
            cv.fill(x, y + 1.0, x + 1.0, y + h - 1.0, color);
            cv.fill(x + w - 1.0, y + 1.0, x + w, y + h - 1.0, color);
        }
        for (c, col) in cols.iter().enumerate() {
            let x = l + 5.0 + c as f32 * 22.0;
            sub(cv, x, t + 8.0, 18.0, 18.0, 176.0, 54.0);
            g.item(cv, col.head.clone(), x + 1.0, t + 9.0);
            let shut = inv.carried.clone().is_some_and(|s| !Self::accepts(&root, col, s.id));
            for (i, cell) in col.cells.iter().enumerate() {
                let [cx, cy] = Self::cell_at(c, i);
                sub(cv, l + cx - 1.0, t + cy - 1.0, 18.0, 18.0, 176.0, if shut { 36.0 } else if c == 0 { 0.0 } else { 18.0 });
                if let Some((_, s, _)) = cell {
                    g.item(cv, s.clone(), l + cx, t + cy);
                }
            }
        }
        for i in 0..36 {
            let [x, y] = Self::inv_at(i);
            let (x, y) = (l + x, t + y);
            if i == inv.selected {
                cv.fill(x, y, x + 16.0, y + 16.0, 1_348_235_500);
            }
            if let Some(s) = inv.slots[i].clone() {
                if cols.iter().any(|c| !c.cells.is_empty() && Self::accepts(&root, c, s.id)) {
                    cv.fill(x, y, x + 16.0, y + 16.0, -1_605_328_816i32 as u32);
                }
                g.item(cv, s, x, y);
            }
        }
        let name = g.stack_name(&held);
        let w = g.text_width(&name);
        g.text(cv, &name, l + 180.0 - (w / 2.0).floor(), t + 15.0, 0xFFFF_FF00, true);
        let (under, at) = match hover {
            Some(Hover::Inv(i)) => (inv.slots[i].clone(), Self::inv_at(i)),
            Some(Hover::Head(c)) => (Some(cols[c].head.clone()), [6.0 + c as f32 * 22.0, 9.0]),
            Some(Hover::Cell(c, i)) => (cols[c].cells[i].as_ref().map(|x| x.1.clone()), Self::cell_at(c, i)),
            None => (None, [0.0; 2]),
        };
        if hover.is_some() {
            cv.fill(l + at[0], t + at[1], l + at[0] + 16.0, t + at[1] + 16.0, 0x80FF_FFFF);
        }
        let (mx, my) = g.mouse;
        if let Some(s) = inv.carried.clone() {
            g.item(cv, s, mx - 8.0, my - 8.0);
        } else if let Some(s) = under.filter(|_| self.drag.is_none()) {
            g.tooltip(&g.lines(&s));
        }
    }
}

// ---- 打印机 ----

#[derive(Clone, Copy, PartialEq, Debug)]
enum St {
    Idle,
    Make(f64),
    Done(f64),
}

pub struct Print {
    pub pos: IVec3,
    search: Edit,
    list: Vec<usize>,
    scroll: f32,
    scrolling: bool,
    pick: Option<usize>,
    st: St,
    hold: bool,
    /// 材料够、机器也打开着。
    ready: bool,
    /// 打开的时刻，立体的样品从这时开始转。
    born: Option<f64>,
    /// 搜索词变了，还没重新找。
    stale: bool,
    /// 截图自测：材料一认出来就按住制作。
    want: bool,
    pub field: [f32; 4],
}

/// 有没有立体的模型。
fn solid(id: BlockId) -> bool {
    def(id).is_some_and(|d| look::solid(&d.name))
}

fn short_name(id: BlockId) -> &'static str {
    let n = Stack::new(id, 1).name();
    short(n).unwrap_or(n)
}

/// 写着这个名字的材料可以是哪些东西。
pub fn choices(need: &str) -> Vec<Stack> {
    match need.strip_prefix('#') {
        Some("forge:ingots/copper") => Stack::named("copper_ingot", 1).into_iter().collect(),
        Some(t) => rules().tag(t).iter().map(|&i| Stack::new(i, 1)).collect(),
        None => Stack::named(&full(need), 1).or_else(|| Stack::named(need, 1)).into_iter().collect(),
    }
}

/// 按住多久做好。
fn making(id: BlockId) -> f64 {
    match def(id) {
        Some(d) if d.gun.is_some() => 1000.0,
        Some(d) if d.part.is_some() => 750.0,
        _ => 500.0,
    }
}

const COOL: f64 = 600.0;

impl Print {
    pub fn new(pos: IVec3) -> Self {
        let mut p = Self { pos, search: Edit::new("", 50), list: Vec::new(), scroll: 0.0, scrolling: false, pick: None, st: St::Idle, hold: false, ready: false, born: None, stale: true, want: false, field: [0.0; 4] };
        p.search.focus();
        p
    }

    /// 截图自测：选好第 `i` 条，`craft` 是按着制作。
    pub fn test(&mut self, i: usize, craft: bool) {
        (self.pick, self.want) = (Some(i), craft);
    }

    fn refresh(&mut self, g: &Gui) {
        let want = self.search.text().to_lowercase();
        let ok = |id: BlockId| want.is_empty() || g.item_name(id).to_lowercase().contains(&want) || Stack::new(id, 1).name().contains(&want);
        self.list = (0..data().prints.len()).filter(|&i| ok(data().prints[i].id)).collect();
        self.scroll = 0.0;
    }

    pub fn corner(g: Spot) -> [f32; 2] {
        [((g.size.0 - 312.0) / 2.0).floor(), ((g.size.1 - 151.0) / 2.0).floor()]
    }

    /// 还能往下滚几行。
    fn rows(&self) -> usize {
        self.list.len().div_ceil(6).saturating_sub(7)
    }

    fn first(&self) -> usize {
        (self.scroll * self.rows() as f32 + 0.5) as usize * 6
    }

    fn hover(&self, g: Spot) -> Option<usize> {
        let [l, t] = Self::corner(g);
        let (x, y) = (g.mouse.0 - l - 8.0, g.mouse.1 - t - 17.0);
        if !(0.0..108.0).contains(&x) || !(0.0..126.0).contains(&y) {
            return None;
        }
        self.list.get(self.first() + (y / 18.0) as usize * 6 + (x / 18.0) as usize).copied()
    }

    fn on_button(g: Spot) -> bool {
        let [l, t] = Self::corner(g);
        let (x, y) = (g.mouse.0 - l - 256.0, g.mouse.1 - t - 115.0);
        (0.0..46.0).contains(&x) && (0.0..20.0).contains(&y)
    }

    fn slide(&mut self, g: Spot) {
        let top = Self::corner(g)[1] + 18.0;
        self.scroll = ((g.mouse.1 - top - 7.5) / (112.0 - 15.0)).clamp(0.0, 1.0);
    }

    pub fn input(&mut self, g: Spot, inv: &PlayerItems, e: In, now: f64, out: &mut Vec<Out>) {
        let [l, t] = Self::corner(g);
        let was = self.search.text();
        match e {
            In::Move if self.scrolling => self.slide(g),
            In::Wheel(y) if self.rows() > 0 => self.scroll = (self.scroll - y / self.rows() as f32).clamp(0.0, 1.0),
            In::Down(0, _) => {
                let (x, y) = (g.mouse.0 - l, g.mouse.1 - t);
                if (121.0..133.0).contains(&x) && (18.0..144.0).contains(&y) {
                    self.scrolling = self.rows() > 0;
                } else if let Some(i) = self.hover(g) {
                    if !matches!(self.st, St::Make(_)) {
                        self.pick = Some(i);
                        self.ready = data().prints[i].need.iter().all(|n| enough(inv, n));
                        out.push(Out::Sound("crafting_item_selected"));
                    }
                } else if Self::on_button(g) && self.ready && self.st == St::Idle && self.pick.is_some() {
                    (self.st, self.hold) = (St::Make(now), true);
                    out.push(Out::Craft(self.pos, true));
                }
            }
            In::Up(0) => (self.scrolling, self.hold) = (false, false),
            In::Key(k, paste) => out.extend(self.search.key(&k, paste.as_deref()).map(Out::Copy)),
            In::Text(s) => {
                self.search.preedit(String::new());
                self.search.insert(&s);
            }
            In::Preedit(s) => self.search.preedit(s),
            _ => {}
        }
        self.stale |= self.search.text() != was;
    }

    /// 关掉之前：正在做的停下。
    pub fn close(&self, out: &mut Vec<Out>) {
        if let St::Make(_) = self.st {
            out.push(Out::Craft(self.pos, false));
        }
    }

    pub fn frame(&mut self, inv: &PlayerItems, now: f64, at: Option<At>, out: &mut Vec<Out>) {
        if !matches!(at, Some(At::Idle | At::Crafting)) {
            out.push(Out::Close);
        }
        let p = self.pick.map(|i| &data().prints[i]);
        self.ready = p.is_some_and(|p| p.need.iter().all(|n| enough(inv, n)));
        if self.ready && std::mem::take(&mut self.want) {
            (self.st, self.hold) = (St::Make(now), true);
            out.push(Out::Craft(self.pos, true));
        }
        match self.st {
            St::Make(_) if !self.hold || !self.ready => {
                self.st = St::Idle;
                out.push(Out::Craft(self.pos, false));
            }
            St::Make(t) if now - t >= making(p.unwrap().id) => {
                out.push(Out::Send(Ask::Print { pos: self.pos.to_array(), recipe: self.pick.unwrap() as u32 }));
                (self.st, self.hold) = (St::Done(now), false);
                out.push(Out::Craft(self.pos, false));
                out.push(Out::Sound("crafting_completed"));
            }
            St::Done(t) if now - t >= COOL => self.st = St::Idle,
            _ => {}
        }
    }

    fn cooling(&self, now: f64) -> Option<f32> {
        match self.st {
            St::Done(t) => Some(((now - t) / COOL).clamp(0.0, 1.0) as f32),
            _ => None,
        }
    }

    pub fn draw_model(&mut self, g: Spot, paint: &mut Paint, size: (f32, f32), now: f64) {
        darken(paint, size);
        let angle = ((now - *self.born.get_or_insert(now)) * 0.036 % 3600.0) as f32;
        let [l, t] = Self::corner(g);
        let k = 1.0 / 328.0;
        let window = [l + 151.0, t + 23.0, l + 300.0, t + 98.0];
        paint.back(look::texture(CRAFT.0), false, &quad(window, [151.0 * k, 23.0 * k, 300.0 * k, 98.0 * k], size, WHITE, WHITE));
        let cool = self.cooling(now);
        if let Some(c) = cool {
            let green = |a: f32| [0.0, 1.0, 0.0, 1.0 - (1.0 - a / 255.0 * (1.0 - c)).powf(1.6)];
            paint.back(look::white(), false, &quad(window, ALL, size, green(32.0), green(96.0)));
            let i = (c * 36.0).min(35.0) as u32;
            let (u, v) = ((i % 6) as f32 / 6.0, (i / 6) as f32 / 6.0);
            paint.back(look::texture(GLOW), false, &quad([l + 139.0, t - 30.0, l + 314.0, t + 145.0], [u, v, u + 1.0 / 6.0, v + 1.0 / 6.0], size, WHITE, WHITE));
        }
        let Some(p) = self.pick.map(|i| &data().prints[i]).filter(|p| solid(p.id)) else { return };
        let zoom = 1.0 + cool.map_or(0.0, |c| 0.2 * ((c * 2.0 + 1.0) * std::f32::consts::PI).sin());
        let root = Mat4::from_translation(Vec3::new(l + 230.0, (g.size.1 / 2.0).floor() - 18.0 + (angle * std::f32::consts::PI * 0.02).cos() * 2.0, 100.0))
            * spin(-30.0, 150.0)
            * Mat4::from_scale(Vec3::splat(zoom))
            * Mat4::from_rotation_y((angle - 90.0).to_radians())
            * Mat4::from_scale(Vec3::new(80.0, -80.0, 80.0));
        show(paint, &Stack::new(p.id, 1), root, None);
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &PlayerItems, now: f64, at: Option<At>) {
        if std::mem::take(&mut self.stale) {
            self.refresh(g);
        }
        let [l, t] = Self::corner(g.spot());
        let hover = self.hover(g.spot());
        {
            // 中间空出预览窗：立体的枪在下面
            for [x0, y0, x1, y1] in [[0.0, 0.0, 312.0, 23.0], [0.0, 23.0, 151.0, 98.0], [300.0, 23.0, 312.0, 98.0], [0.0, 98.0, 312.0, 151.0]] {
                cv.blit(CRAFT, l + x0, t + y0, x1 - x0, y1 - y0, x0, y0, 0xFFFF_FFFF);
            }
        }
        self.field = [l + 46.0, t + 6.0, 89.0, 9.0];
        self.search.draw_bare(g, [l + 42.0, t + 6.0, 89.0, 9.0], true);
        let s = if self.rows() > 0 { "scroller" } else { "scroller_disabled" };
        cv.sprite(&format!("minecraft:container/creative_inventory/{s}"), l + 121.0, t + 18.0 + (109.0 * self.scroll).floor(), 12, 15);
        let first = self.first();
        for (k, &i) in self.list.iter().skip(first).take(42).enumerate() {
            let (x, y) = (l + 9.0 + (k % 6) as f32 * 18.0, t + 18.0 + (k / 6) as f32 * 18.0);
            g.item(cv, Stack::new(data().prints[i].id, 1), x, y);
            if hover == Some(i) {
                cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
            }
        }
        let pick = self.pick.map(|i| &data().prints[i]);
        let mut tip = hover.map(|i| Stack::new(data().prints[i].id, 1));
        for (k, n) in pick.iter().flat_map(|p| &p.need).enumerate() {
            let (x, y) = (l + 151.0 + (k % 5) as f32 * 18.0, t + 108.0 + (k / 5) as f32 * 18.0);
            if !enough(inv, n) {
                cv.blit(CRAFT, x - 1.0, y - 1.0, 18.0, 18.0, 48.0, 151.0, 0xFFFF_FFFF);
            }
            let all = choices(&n.0);
            let Some(s) = all.get((now / 1000.0) as usize % all.len().max(1)) else { continue };
            g.item(cv, Stack { count: n.1.min(255) as u8, ..s.clone() }, x, y);
            let (mx, my) = (g.mouse.0 - x, g.mouse.1 - y);
            if (-1.0..17.0).contains(&mx) && (-1.0..17.0).contains(&my) {
                cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
                tip = Some(s.clone());
            }
        }
        if let Some(p) = pick.filter(|p| !solid(p.id)) {
            cv.scaled(3.0, |cv| g.item(cv, Stack::new(p.id, 1), (l + 201.0) / 3.0, (t + 36.0) / 3.0));
        }
        let done = match self.st {
            St::Make(s) => ((now - s) / making(pick.unwrap().id)).clamp(0.0, 1.0) as f32,
            _ => 0.0,
        };
        if done > 0.0 {
            cv.gradient(l + 151.0, t + 98.0 - (75.0 * done).floor(), l + 300.0, t + 98.0, 268_500_736, 1_342_242_560);
        }
        let name = pick.map_or(g.tr("label.pointblank.craft"), |p| g.item_name(p.id));
        let w = g.text_width(&name);
        g.text(cv, &name, l + 225.0 - (w / 2.0).floor(), t + 8.0, 0xFFFF_FF00, true);

        let over = Self::on_button(g.spot());
        let making = matches!(self.st, St::Make(_));
        let live = self.ready && (self.st == St::Idle || making) && matches!(at, Some(At::Idle | At::Crafting));
        let v = if !live { 72.0 } else if making { 52.0 } else if over { 92.0 } else { 32.0 };
        let (x, y) = (l + 256.0, t + 115.0);
        // 九宫格压成两半：46 宽正好不用拉
        cv.blit(BUTTONS, x, y, 23.0, 20.0, 0.0, v, 0xFFFF_FFFF);
        cv.blit(BUTTONS, x + 23.0, y, 23.0, 20.0, 25.0, v, 0xFFFF_FFFF);
        if done > 0.0 {
            cv.fill(x, y + 20.0 - (20.0 * done).floor(), x + 46.0, y + 20.0, -2_147_434_496i32 as u32);
        }
        let text = g.tr("label.pointblank.craft");
        let w = g.text_width(&text);
        g.text(cv, &text, x + 23.0 - (w / 2.0).floor(), y + 6.0, if live { 0xFFFF_FFFF } else { 0xFFA0_A0A0 }, true);
        if let Some(s) = tip {
            g.tooltip(&g.lines(&s));
        } else if over && !making {
            let line = g.tr("message.pointblank.press_and_hold_to_craft");
            g.tooltip(&[(line, 0xFFFF_FFFF)]);
        }
    }
}

// ---- 拿着枪时的画面 ----

fn outlined(g: &Gui, cv: &mut Canvas, s: &str, x: f32, y: f32, color: u32) {
    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
        g.text(cv, s, x + dx, y + dy, 0xFF00_0000, false);
    }
    g.text(cv, s, x, y, color, false);
}

/// 快捷栏旁边的弹药数；target = 准星指着能右键的方块，提示按哪个键。
pub fn hud(guns: &Guns, g: &mut dyn GuiGraphics, inv: &PlayerItems, use_key: Option<&str>) {
    let pen = Pen::new(g);
    let (g, mut cv) = pen.split((0.0, 0.0), false, false);
    let (g, cv) = (&g, &mut cv);
    let both = guns.main.is_some() && guns.off.is_some();
    for h in [&guns.main, &guns.off].into_iter().flatten() {
        let Some(mode) = h.b.mode() else { continue };
        let mode = g.tr(&mode.label);
        let count = match guns.saying(h.off) {
            Some(key) => g.tr(key),
            None if h.b.endless() => "∞".into(),
            None => format!("{}/{}", h.m.ammo, h.b.capacity()),
        };
        let (a, b) = (g.text_width(&count), g.text_width(&mode));
        let w = 9.0 + a.max(b);
        let cx = (g.size.0 / 2.0).floor();
        let y = g.size.1 - 22.0;
        let left = both && h.off;
        let x = if left { cx - 97.0 - w - if inv.slots[PlayerItems::OFFHAND].is_some() { 29.0 } else { 0.0 } } else { cx + 97.0 };
        panel(cv, x, y, w, 22.0);
        let at = |tw: f32| if left { x + w - 5.0 - tw } else { x + 5.0 };
        outlined(g, cv, &count, at(a), y - 5.0, 0xFFFF_FFFF);
        outlined(g, cv, &mode, at(b), y + 7.0, 0xFF7A_AF20);
    }
    if let Some(k) = use_key {
        let s = format!("[{k}]");
        let (x, y) = ((g.size.0 / 2.0).floor() - 12.0, (g.size.1 / 2.0).floor() + 12.0);
        g.text(cv, &s, x, y, 0xFFFF_FFFF, true);
    }
}

/// ammo.png 左上 160×32 那块，边 18×4，中间拉开。
fn panel(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    let bx = 18f32.min((w / 2.0).floor());
    let xs = [(0.0, bx, 0.0, bx), (bx, w - 2.0 * bx, 18.0, 124.0), (w - bx, bx, 160.0 - bx, bx)];
    let ys = [(0.0, 4.0, 0.0, 4.0), (4.0, h - 8.0, 4.0, 24.0), (h - 4.0, 4.0, 28.0, 4.0)];
    for (dx, dw, u, uw) in xs {
        for (dy, dh, v, vh) in ys {
            if dw > 0.0 {
                cv.stretch(AMMO, x + dx, y + dy, dw, dh, [u, v, uw, vh]);
            }
        }
    }
}

/// 能双持的枪图标右上角的小 A。
pub fn badge(g: &mut dyn GuiGraphics, x: i32, y: i32) {
    let (x, y) = (x as f32, y as f32);
    let pen = Pen::new(g);
    let (g, mut cv) = pen.split((0.0, 0.0), false, false);
    cv.fill(x + 10.0, y, x + 16.0, y + 6.0, -736_178i32 as u32);
    cv.fill(x + 10.5, y + 0.5, x + 15.5, y + 5.5, -652_994_528i32 as u32);
    // 半大的字：画布缩一半再画
    cv.scaled(0.5, |cv| g.text(cv, "A", (x + 11.6) * 2.0, (y + 1.2) * 2.0, -3_656i32 as u32, false));
}

/// 拿着枪时要按交互键才能用的方块。
pub fn usable(id: BlockId) -> bool {
    let k = kind(id);
    let tag = |t: &str| reg().tag(id, t);
    let name = reg().block(id).name;
    // Point Blank 2.2.0 的 ClientEventHandler.isInteractableBlock 看菜单。蓝图架有格子，但只能直接取放。
    (slot_count(id) > 0 && name != "blueprint_shelf")
        || matches!(k, Kind::CraftingTable | Kind::Stonecutter | Kind::Anvil | Kind::EnderChest | Kind::Sign | Kind::Bed)
        || name == PRINTER
        || name == "lever"
        || ["doors", "trapdoors", "fence_gates", "buttons"].iter().any(|t| tag(t))
}

/// 现在是不是只看得见镜子里的画面（标枪）：别的界面都收起来。
pub fn through_scope(guns: &Guns) -> bool {
    guns.main.as_ref().is_some_and(|m| m.m.aiming && m.b.gun().scope_overlay.is_some() && !m.m.st.reloading())
}

/// 标枪的瞄准画面和锁定框。
pub fn scope(guns: &Guns, paint: &mut Paint, size: (f32, f32), pt: f32) {
    let Some(h) = guns.main.as_ref().filter(|_| through_scope(guns)) else { return };
    let gun = h.b.gun();
    let side = size.1 * 3.3;
    let cx = size.0 / 2.0 - guns.scope_lean.yaw as f32 * 5000.0;
    let cy = size.1 / 2.0 - guns.scope_lean.pitch as f32 * 5000.0 + h.kick.off.pos[2] as f32 * 50.0;
    let c = [1.0, 1.0, 1.0, h.aim.value as f32];
    let r = side / 2.0;
    let name = look::texture;
    paint.back(name(gun.scope_overlay.as_ref().unwrap()), false, &quad([cx - r, cy - r, cx + r, cy + r], ALL, size, c, c));
    if let Some(n) = &gun.lock_overlay {
        let [a, b] = guns.lock.count.map(|v| v as f32);
        let open = 1.0 - (a + (b - a) * pt) / guns.lock.max.max(1) as f32;
        let half = side * 0.1;
        let off = half * 0.4 * open;
        for (sx, sy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let (x, y) = (cx + (sx - 1.0) * half + (sx * 2.0 - 1.0) * off, cy + (sy - 1.0) * half + (sy * 2.0 - 1.0) * off);
            let uv = [sx * 0.5, sy * 0.5, sx * 0.5 + 0.5, sy * 0.5 + 0.5];
            paint.back(name(n), false, &quad([x, y, x + half, y + half], uv, size, c, c));
        }
    }
}

// ---- 接到引擎的界面上 ----

pub enum Page {
    Parts(Box<Parts>),
    Print(Box<Print>),
}

/// 输入先排着，画的时候才有字宽可量，那时处理。
pub struct GunScreen {
    app: Shared,
    page: Page,
    /// 再按一次关掉的键。
    shut: Option<KeyMapping>,
    queue: Vec<((f32, f32), Mods, In)>,
    at: (f32, f32),
    mods: Mods,
}

pub fn screen(app: Shared, page: Page, shut: Option<KeyMapping>) -> GunScreen {
    GunScreen { app, page, shut, queue: Vec::new(), at: (0.0, 0.0), mods: Mods::default() }
}

impl GunScreen {
    fn push(&mut self, e: In) -> bool {
        self.queue.push((self.at, self.mods, e));
        true
    }

    fn does(&self, printers: &mut Printers, now: f64, list: Vec<Out>, ask: Option<&modapi::Payload<Ask>>) {
        for o in list {
            match o {
                Out::Sound(n) => self.app.actions.play_sound("player", full(n), None, 1.0, 1.0),
                Out::Copy(s) => self.app.screens.set_clipboard(s),
                Out::Close => self.app.screens.close(),
                Out::Craft(p, on) => printers.craft(p, now, on),
                Out::Send(a) => {
                    if let Some(ask) = ask {
                        ask.send_to_server(a);
                    }
                }
            }
        }
    }
}

fn button(b: i32) -> Option<u16> {
    match b {
        modapi::client::MOUSE_LEFT => Some(0),
        modapi::client::MOUSE_RIGHT => Some(1),
        modapi::client::MOUSE_MIDDLE => Some(2),
        _ => None,
    }
}

impl Screen for GunScreen {
    fn id(&self) -> &str {
        match self.page {
            Page::Parts(_) => "pointblank:attachments",
            Page::Print(_) => "pointblank:printer",
        }
    }
    fn init(&mut self, _: &mut ScreenCtx) {}
    fn is_pause_screen(&self) -> bool {
        false
    }
    fn draws_background(&self) -> bool {
        true
    }
    fn render_models(&mut self, g: &mut dyn ModelCanvas, width: f32, height: f32) {
        let a = self.app.clone();
        let a = a.lock();
        g.panel(flat((width, height)));
        let spot = Spot { size: (width.floor(), height.floor()), mouse: self.at };
        let mut paint = Paint(g);
        match &mut self.page {
            Page::Parts(p) => p.draw_model(spot, &a.snap.items, &mut paint, (width, height), a.snap.now),
            Page::Print(p) => p.draw_model(spot, &mut paint, (width, height), a.snap.now),
        }
    }
    fn render(&mut self, g: &mut dyn GuiGraphics, mx: i32, my: i32, _: f32) {
        let app = self.app.clone();
        let mut a = app.lock();
        let a = &mut *a;
        let (inv, now) = (&a.snap.items, a.snap.now);
        self.at = (mx as f32, my as f32);
        let pen = Pen::new(g);
        let (mut gui, mut cv) = pen.split(self.at, self.mods.shift, self.mods.ctrl);
        let mut out = Vec::new();
        let list = std::mem::take(&mut self.queue);
        for (at, e) in list.into_iter().map(|(at, _, e)| (at, e)).chain([(self.at, In::Move)]) {
            let spot = Spot { size: gui.size, mouse: at };
            match &mut self.page {
                Page::Parts(p) => p.input(spot, inv, e, now, &mut out),
                Page::Print(p) => p.input(spot, inv, e, now, &mut out),
            }
        }
        match &mut self.page {
            Page::Parts(p) => {
                p.frame(inv, now, &mut out);
                p.draw(&mut gui, &mut cv, inv);
            }
            Page::Print(p) => {
                let at = a.guns.printers.at(p.pos);
                p.frame(inv, now, at, &mut out);
                p.draw(&mut gui, &mut cv, inv, now, at);
            }
        }
        self.does(&mut a.guns.printers, now, out, a.ask.as_ref());
    }
    fn key_pressed(&mut self, k: &KeyInput, cx: &mut ScreenCtx) -> bool {
        /// V 的键码。
        const V: i32 = 25;
        self.mods = k.mods;
        let parts = matches!(self.page, Page::Parts(_));
        if parts && (cx.inventory_key == Some(InventoryKey::Inventory) || self.shut.as_ref().is_some_and(|o| o.matches(k))) {
            cx.screens.close();
            return true;
        }
        let paste = if k.mods.ctrl && k.key == V { (cx.clipboard)() } else { None };
        self.push(In::Key(*k, paste))
    }
    fn key_released(&mut self, k: &KeyInput) -> bool {
        self.mods = k.mods;
        true
    }
    fn char_typed(&mut self, ch: char) -> bool {
        self.push(In::Text(ch.into()))
    }
    fn preedit(&mut self, text: &str) {
        self.push(In::Preedit(text.into()));
    }
    fn text_field(&self) -> Option<[i32; 4]> {
        if let Page::Print(p) = &self.page { Some(p.field.map(|v| v as i32)) } else { None }
    }
    fn mouse_clicked(&mut self, x: f64, y: f64, b: i32) -> bool {
        self.at = (x as f32, y as f32);
        let shift = self.mods.shift;
        button(b).is_some_and(|b| self.push(In::Down(b, shift)))
    }
    fn mouse_released(&mut self, x: f64, y: f64, b: i32) -> bool {
        self.at = (x as f32, y as f32);
        button(b).is_some_and(|b| self.push(In::Up(b)))
    }
    fn mouse_dragged(&mut self, x: f64, y: f64, _: i32, _: f64, _: f64) -> bool {
        self.at = (x as f32, y as f32);
        self.push(In::Move)
    }
    fn mouse_scrolled(&mut self, x: f64, y: f64, d: f64) -> bool {
        self.at = (x as f32, y as f32);
        self.push(In::Wheel(d as f32))
    }
    fn on_close(&mut self, screens: &Screens) {
        screens.close();
    }
    /// 正在做的停下；手上拿着的放回物品栏，服务端记着开着的那台也清掉。
    fn removed(&mut self) {
        let app = self.app.clone();
        let mut a = app.lock();
        let a = &mut *a;
        let mut out = Vec::new();
        if let Page::Print(p) = &self.page {
            p.close(&mut out);
        }
        out.push(Out::Send(Ask::Closed));
        self.does(&mut a.guns.printers, a.snap.now, out, a.ask.as_ref());
    }
}

// ---- 配方查看 ----

/// 打印机的配方。
pub fn printing() -> Category {
    let printer = Stack::named(PRINTER, 1);
    let list = data().prints.iter().map(|p| {
        let slot = |x, y, role, items| RecipeSlot { x, y, role, big: role == Role::Out, bare: false, items };
        let mut slots: Vec<RecipeSlot> = p
            .need
            .iter()
            .enumerate()
            .map(|(i, (n, c))| {
                let items = choices(n).into_iter().map(|s| Stack { count: *c as u8, ..s }).collect();
                slot((i % 3 * 18 + 1) as f32, (i / 3 * 18 + 1) as f32, Role::In, items)
            })
            .collect();
        slots.push(slot(95.0, 10.0, Role::Out, vec![Stack { count: p.count as u8, ..Stack::new(p.id, 1) }]));
        Entry { slots, parts: vec![Part::Arrow(61.0, 10.0)], shapeless: false, place: None, nth: 0 }
    });
    Category {
        uid: "printing",
        title: "pointblank.printing".into(),
        icon: printer.clone().unwrap_or(Stack::new(data().prints[0].id, 1)),
        flame: false,
        w: 116.0,
        h: 36.0,
        stations: printer.into_iter().collect(),
        list: list.collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench;
    use modapi::Slot;

    #[test]
    fn blueprint_shelf_has_no_menu_hint() {
        crate::testkit::install();
        let shelf = reg().default_of("blueprint_shelf").unwrap();
        assert_eq!(slot_count(shelf), 9);
        assert!(!usable(shelf));
        assert!(usable(reg().default_of("chest").unwrap()));
    }

    fn own(n: &str) -> Slot {
        crate::testkit::install();
        Stack::named(&full(n), 1)
    }

    /// 装上、拆下配件，列跟着变；拆下来的东西原样回来。
    #[test]
    fn swap_parts() {
        let gun = own("m16a1").unwrap();
        let mut inv = PlayerItems::new(&[const { None }; 36], None, 0);
        inv.slots[inv.selected] = Some(gun.clone());
        let held = |inv: &PlayerItems| inv.selected_stack().unwrap();
        let mut p = Parts::new();
        let cols = p.cols(&held(&inv));
        assert_eq!(cols.len(), 1);
        let mut out = Vec::new();
        // 点第 c 列第 i 格，手上拿着 `s`；中间是服务端做的
        let mut hit = |p: &mut Parts, inv: &mut PlayerItems, cols: &[Col], c: usize, i: usize, s: Slot| {
            inv.carried = s;
            let at = cols[c].cells[i].as_ref().map(|x| x.0.clone());
            p.ask(inv, &cols[c].path, i);
            p.settle(inv, 0.0, &mut out);
            assert!(p.asked.is_some(), "服务端还没改好，接着等");
            bench::part(inv, &cols[c].path, at.as_deref(), false);
            p.settle(inv, 0.0, &mut out);
            assert!(p.asked.is_none());
            inv.carried.clone()
        };
        let kit = own("m16a3kit").unwrap();
        assert!(Parts::accepts(&stack::build(&held(&inv)), &cols[0], kit.id));
        assert_eq!(hit(&mut p, &mut inv, &cols, 0, 0, Some(kit)), None);
        let cols = p.cols(&held(&inv));
        assert!(cols.len() > 1 && cols[0].cells[0].as_ref().is_some_and(|c| c.2 == Some(1)));
        let acog = own("acog").unwrap();
        assert!(Parts::accepts(&stack::build(&held(&inv)), &cols[1], acog.id));
        assert_eq!(hit(&mut p, &mut inv, &cols, 1, 1, Some(acog.clone())), None);
        let cols = p.cols(&held(&inv));
        assert!(!Parts::accepts(&stack::build(&held(&inv)), &cols[1], acog.id));
        assert_eq!(hit(&mut p, &mut inv, &cols, 1, 1, None).map(|s| s.name()), Some("pointblank:acog"));
        let cols = p.cols(&held(&inv));
        hit(&mut p, &mut inv, &cols, 0, 0, None);
        assert_eq!(held(&inv), gun);
        assert_eq!(out.len(), 4, "装两次、拆两次，各响一声");
    }

    /// 打印机的每条配方都认得出材料，配方查看里也列着。
    #[test]
    fn prints() {
        crate::testkit::install();
        assert!(data().prints.len() > 100);
        for p in &data().prints {
            assert!(!p.need.is_empty() && p.need.len() <= 10);
            for (n, _) in &p.need {
                assert!(!choices(n).is_empty(), "{n}");
            }
        }
        let c = printing();
        assert_eq!((c.uid, c.list.len(), c.stations.len()), ("printing", data().prints.len(), 1));
        assert!(c.list.iter().all(|e| e.slots.iter().all(|s| !s.items.is_empty())));
    }
}
