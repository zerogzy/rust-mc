//! 枪的两个界面：改枪（AttachmentManagerScreen）和武器打印机（CraftingScreen），以及手里有枪时快捷栏旁边的弹药数、
//! 标枪的瞄准镜画面、说明文字。立体的枪画在 `Paint` 的 panel 层，别的画在它上面的界面画布。

use gfx::FxVertex;
use glam::{EulerRot, IVec3, Mat4, Quat, Vec3, Vec4};
use std::collections::{BTreeSet, HashMap};
use winit::keyboard::KeyCode;
use world::BlockId;

use super::data::{self, Cond, Ctx, data, def, gun_of};
use super::look::{self, Layer, Paint, assemble, vert};
use super::printer::At;
use super::stack::{self, Build};
use super::{Guns, view};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::{Edit, Reply};
use crate::gui::screen::{stack_lines, tooltip};
use crate::home::{Do, page::HomePage};
use crate::inventory::{Inventory, Stack};

/// 界面要外面办的事。
pub enum Out {
    Sound(&'static str),
    Throw(Stack),
    /// 打印机吐出来、背包放不下的。
    Spill(IVec3, Stack),
    /// 打印机开始 / 停下。
    Craft(IVec3, bool),
    Copy(String),
    /// 家具的界面要做的事；电脑里的电子音。
    Home(Do),
    Retro(&'static str),
    /// 轻松建造的轮盘、设置界面上点了什么。
    Build(crate::effortless::wheel::Do),
    Eff(Box<crate::effortless::screens::Apply>),
    Close,
    /// 快捷栏上面的提示（翻译键）。
    Say(&'static str),
}

pub enum Page {
    Parts(Parts),
    Print(Box<Print>),
    /// 家具的（起名、画门垫、电脑）。
    Home(Box<HomePage>),
    /// 轻松建造的轮盘。
    Wheel(Box<crate::effortless::wheel::Wheel>),
    /// 轻松建造的设置、图案、剪贴板界面。
    Build(Box<crate::effortless::screens::Screen>),
    /// 精妙背包的界面（要 Level，输入 / 每帧 / 画 / 关在 main.rs 里单独转给它）。
    Pack(Box<crate::backpack::screen::Screen>),
    /// 森罗烧烤高级厨具架的快捷界面（按住 Caps Lock）。
    Rack(Box<crate::kgrack::Shortcut>),
    /// 沉浸工程的工程师手册。
    Manual(Box<crate::manual::Manual>),
    /// 沉浸原油的勘测图。
    Survey(Box<crate::survey::SurveyPage>),
    /// 沉浸原油的投影仪。
    Projector(Box<crate::projector::ProjectorPage>),
}

/// 点一下、松开、滚轮、按键。
#[derive(Clone, Copy)]
pub enum In<'a> {
    Move,
    Down(u16, bool),
    Up(u16),
    Wheel(f32),
    Key(KeyCode, Option<&'a str>, bool, bool),
    Release(KeyCode),
    Commit(&'a str),
    Preedit(&'a str),
}

impl Page {
    pub fn input(&mut self, g: &mut Gui, inv: &mut Inventory, e: In, now: f64, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        match self {
            Page::Parts(p) => p.input(g, inv, e, now, out),
            Page::Print(p) => p.input(g, inv, e, now, paste, out),
            Page::Home(p) => p.input(g, e, paste, out),
            Page::Wheel(w) => match e {
                In::Down(b, shift) => {
                    w.key(KeyCode::F24, shift);
                    out.extend(w.click(b == 0).map(Out::Build));
                }
                In::Wheel(d) => out.extend(w.wheel(d).map(Out::Build)),
                In::Key(code, _, shift, _) => w.key(code, shift),
                In::Release(code) => w.release(code),
                _ => {}
            },
            Page::Build(b) => b.input(g, e, paste, out),
            Page::Pack(_) => {}
            Page::Rack(r) => r.input(g, e, out),
            Page::Manual(m) => m.input(g, e, paste, out),
            Page::Survey(_) => {}
            Page::Projector(p) => p.input(g, inv, e, paste, out),
        }
    }

    pub fn typing(&self) -> Option<[f32; 4]> {
        match self {
            Page::Parts(_) => None,
            Page::Print(p) => Some(p.field),
            Page::Home(p) => p.typing(),
            Page::Wheel(_) | Page::Rack(_) | Page::Survey(_) => None,
            Page::Build(b) => b.typing(),
            Page::Pack(p) => p.typing(),
            Page::Manual(m) => m.typing(),
            Page::Projector(p) => p.typing(),
        }
    }

    /// 关掉之前：手上拿的放回去，打印机停下。
    pub fn close(&mut self, inv: &mut Inventory, out: &mut Vec<Out>) {
        if let Some(s) = inv.carried.take() {
            let left = inv.add(s, false);
            out.extend(s.with(left).map(Out::Throw));
        }
        if let Page::Print(p) = self
            && let St::Make(_) = p.st
        {
            out.push(Out::Craft(p.pos, false));
        }
    }

    /// 每帧。at：打印机现在怎么样。
    pub fn frame(&mut self, inv: &mut Inventory, now: f64, dt: f64, at: Option<At>, out: &mut Vec<Out>) {
        match self {
            Page::Parts(p) => {
                p.blink.retain(|b| now - b.1 < 750.0);
                if !inv.selected_stack().is_some_and(|s| stands(&s)) {
                    out.push(Out::Close);
                }
            }
            Page::Print(p) => p.frame(inv, now, dt, at, out),
            Page::Home(_) => {}
            Page::Build(_) | Page::Pack(_) | Page::Rack(_) | Page::Manual(_) | Page::Survey(_) | Page::Projector(_) => {}
            Page::Wheel(w) => {
                if w.frame(dt) {
                    out.push(Out::Close);
                }
            }
        }
    }

    /// 背景和立体的东西。size：界面坐标下屏幕多大（不取整）。
    pub fn draw_model(&mut self, g: &Gui, inv: &Inventory, paint: &mut Paint, size: (f32, f32), now: f64) {
        paint.f.panel_mat = flat(size);
        match self {
            Page::Parts(p) => p.draw_model(g, inv, paint, size, now),
            Page::Print(p) => p.draw_model(g, paint, size, now),
            Page::Home(_) | Page::Wheel(_) | Page::Build(_) | Page::Pack(_) | Page::Rack(_) | Page::Manual(_) | Page::Survey(_) | Page::Projector(_) => {}
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &Inventory, now: f64, at: Option<At>) {
        match self {
            Page::Parts(p) => p.draw(g, cv, inv),
            Page::Print(p) => p.draw(g, cv, inv, now, at),
            Page::Home(p) => p.draw(g, cv),
            Page::Wheel(w) => w.draw(g, cv),
            Page::Build(b) => b.draw(g, cv),
            Page::Pack(_) => {}
            Page::Rack(r) => r.draw(g, cv),
            Page::Manual(m) => m.draw(g, cv, inv),
            Page::Survey(p) => p.draw(g, cv),
            Page::Projector(p) => p.draw(g, cv),
        }
    }
}

/// 这件东西能往上装配件。
pub fn stands(s: &Stack) -> bool {
    def(s.id).is_some_and(|d| d.gun.is_some() || d.part.is_some()) && stack::build(s).hosts()
}

/// 界面坐标 → 裁剪坐标；z 越大越靠前。
fn flat((w, h): (f32, f32)) -> Mat4 {
    Mat4::from_cols(Vec4::new(2.0 / w, 0.0, 0.0, 0.0), Vec4::new(0.0, -2.0 / h, 0.0, 0.0), Vec4::new(0.0, 0.0, 1.0 / 4000.0, 0.0), Vec4::new(-1.0, 1.0, 0.5, 1.0))
}

/// 一块矩形（x0, y0, x1, y1），上下可以不同颜色。
fn quad([x0, y0, x1, y1]: [f32; 4], [u0, v0, u1, v1]: [f32; 4], size: (f32, f32), top: [f32; 4], bottom: [f32; 4]) -> [FxVertex; 4] {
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
    paint.whole(Layer::Panel, &pieces, &Ctx::of(&b), &root, [1.0, 1.0], hot);
}

fn spin(pitch: f32, yaw: f32) -> Mat4 {
    Mat4::from_quat(Quat::from_euler(EulerRot::XYZ, pitch.to_radians(), yaw.to_radians(), 0.0))
}

fn tex(g: &mut Gui, n: &str) -> Option<crate::gui::atlas::Rect> {
    g.tex(&format!("guns/textures/gui/{n}"))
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
}

/// 把东西变成配件的样子再变回来。
fn item_of(b: &Build) -> Stack {
    Stack { tag: stack::tag(b), ..Stack::new(b.id, 1) }
}

fn find<'a>(b: &'a Build, path: &str) -> Option<&'a Build> {
    path.split('/').filter(|n| !n.is_empty()).try_fold(b, |b, n| b.parts.iter().find(|p| p.name() == n))
}

fn category(id: BlockId) -> Option<&'static str> {
    Some(&def(id)?.part.as_ref()?.category)
}

impl Parts {
    pub fn new() -> Self {
        Self { zoom: 1.0, ..Self::default() }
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

    fn corner(g: &Gui) -> [f32; 2] {
        [((g.size.0 - 370.0) / 2.0).floor(), ((g.size.1 - 250.0) / 2.0).floor()]
    }

    fn inv_at(i: usize) -> [f32; 2] {
        if i < 9 { [105.0 + i as f32 * 18.0, 220.0] } else { [105.0 + (i % 9) as f32 * 18.0, 162.0 + (i / 9 - 1) as f32 * 18.0] }
    }

    fn cell_at(c: usize, i: usize) -> [f32; 2] {
        [6.0 + c as f32 * 22.0, 11.0 + (i + 1) as f32 * 18.0]
    }

    fn hover(g: &Gui, cols: &[Col]) -> Option<Hover> {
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
    fn open_air(g: &Gui, cols: &[Col]) -> bool {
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
        let (Some(d), Some(host)) = (def(id), find(root, &col.path)) else { return false };
        host.fits(d) && !host.parts.iter().any(|p| category(p.id) == category(id))
    }

    fn put(&mut self, held: &mut Stack, col: &Col, i: usize, s: Stack, now: f64, out: &mut Vec<Out>) {
        let b = (*stack::build(&s)).clone();
        stack::change(held, |g| {
            if let Some(h) = g.at_mut(&col.path) {
                h.parts.push(b);
            }
        });
        if let Some(c) = self.places.get_mut(&col.path).and_then(|m| m.get_mut(i)) {
            *c = category(s.id).map(String::from);
        }
        self.blink.push((s.name(), now));
        out.push(Out::Sound("guns.attachment_added"));
    }

    fn pull(&mut self, held: &mut Stack, col: &Col, i: usize, now: f64, out: &mut Vec<Out>) -> Option<Stack> {
        let (kind, s, _) = col.cells[i].as_ref()?;
        stack::change(held, |g| {
            if let Some(h) = g.at_mut(&col.path) {
                h.parts.retain(|p| category(p.id) != Some(kind));
            }
        });
        self.blink.push((s.name(), now));
        out.push(Out::Sound("guns.attachment_removed"));
        Some(*s)
    }

    fn input(&mut self, g: &Gui, inv: &mut Inventory, e: In, now: f64, out: &mut Vec<Out>) {
        let Some(mut held) = inv.selected_stack() else { return };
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
                    Hover::Inv(i) if i == inv.selected => {}
                    Hover::Inv(i) if shift => {
                        let Some(s) = inv.items[i] else { return };
                        for (c, col) in cols.iter().enumerate() {
                            if let Some(k) = col.cells.iter().position(|x| x.is_none()).filter(|_| Self::accepts(&root, col, s.id)) {
                                self.put(&mut held, &cols[c], k, s, now, out);
                                sim::item::take(&mut inv.items[i], 1);
                                break;
                            }
                        }
                    }
                    Hover::Inv(i) => click(&mut inv.items[i], &mut inv.carried, b == 1),
                    Hover::Cell(c, i) => {
                        let col = &cols[c];
                        match inv.carried {
                            None => {
                                let Some(s) = self.pull(&mut held, col, i, now, out) else { return };
                                inv.carried = Some(s);
                                if shift {
                                    inv.carried = None;
                                    let left = inv.add(s, false);
                                    inv.carried = s.with(left);
                                }
                            }
                            Some(s) if Self::accepts(&root, col, s.id) => {
                                let old = if col.cells[i].is_some() {
                                    if s.count > 1 {
                                        return;
                                    }
                                    self.pull(&mut held, col, i, now, out)
                                } else {
                                    None
                                };
                                self.put(&mut held, col, i, s, now, out);
                                inv.carried = s.with(s.count - 1).or(old);
                            }
                            _ => {}
                        }
                    }
                    Hover::Head(_) => {}
                }
                inv.items[inv.selected] = Some(held);
            }
            In::Key(code, ..) => {
                // 数字键：和快捷栏那格对调
                let n = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9];
                if let (Some(n), Some(Hover::Inv(i))) = (n.iter().position(|k| *k == code), Self::hover(g, &cols))
                    && n != inv.selected
                    && i != inv.selected
                {
                    inv.items.swap(n, i);
                }
            }
            _ => {}
        }
    }

    fn moved(&self, g: &Gui) -> [f32; 2] {
        match self.drag {
            Some((0, x, y)) => [g.mouse.0 - x, -(g.mouse.1 - y)],
            Some((_, x, y)) => [g.mouse.0 - x, g.mouse.1 - y],
            None => [0.0; 2],
        }
    }

    fn draw_model(&mut self, g: &Gui, inv: &Inventory, paint: &mut Paint, size: (f32, f32), now: f64) {
        darken(paint, size);
        paint.back(look::texture("guns/textures/gui/blueprint-background-2"), true, &quad([0.0, 0.0, size.0, size.1], ALL, size, WHITE, WHITE));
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

    fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &Inventory) {
        let Some(held) = inv.selected_stack() else { return };
        let cols = self.cols(&held);
        let root = stack::build(&held);
        let hover = Self::hover(g, &cols);
        let [l, t] = Self::corner(g);
        let sheet = tex(g, "attachments4");
        let sub = |cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, u: f32, v: f32| {
            if let Some(r) = sheet {
                cv.blit_sub(r, x, y, w, h, u, v, w, h, 0xFFFF_FFFF);
            }
        };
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
            g.item(cv, col.head, x + 1.0, t + 9.0, 0.0);
            let shut = inv.carried.is_some_and(|s| !Self::accepts(&root, col, s.id));
            for (i, cell) in col.cells.iter().enumerate() {
                let [cx, cy] = Self::cell_at(c, i);
                sub(cv, l + cx - 1.0, t + cy - 1.0, 18.0, 18.0, 176.0, if shut { 36.0 } else if c == 0 { 0.0 } else { 18.0 });
                if let Some((_, s, _)) = cell {
                    g.item(cv, *s, l + cx, t + cy, 0.0);
                }
            }
        }
        for i in 0..36 {
            let [x, y] = Self::inv_at(i);
            let (x, y) = (l + x, t + y);
            if i == inv.selected {
                cv.fill(x, y, x + 16.0, y + 16.0, 1_348_235_500);
            }
            if let Some(s) = inv.items[i] {
                if cols.iter().any(|c| !c.cells.is_empty() && Self::accepts(&root, c, s.id)) {
                    cv.fill(x, y, x + 16.0, y + 16.0, -1_605_328_816i32 as u32);
                }
                g.item(cv, s, x, y, 0.0);
            }
        }
        let name = g.stack_name(&held);
        let w = g.text_width(&name);
        g.text(cv, &name, l + 180.0 - (w / 2.0).floor(), t + 15.0, 0xFFFF_FF00, true);
        let (under, at) = match hover {
            Some(Hover::Inv(i)) => (inv.items[i], Self::inv_at(i)),
            Some(Hover::Head(c)) => (Some(cols[c].head), [6.0 + c as f32 * 22.0, 9.0]),
            Some(Hover::Cell(c, i)) => (cols[c].cells[i].as_ref().map(|x| x.1), Self::cell_at(c, i)),
            None => (None, [0.0; 2]),
        };
        if hover.is_some() {
            cv.fill(l + at[0], t + at[1], l + at[0] + 16.0, t + at[1] + 16.0, 0x80FF_FFFF);
        }
        let (mx, my) = g.mouse;
        if let Some(s) = inv.carried {
            g.item(cv, s, mx - 8.0, my - 8.0, 0.0);
        } else if let Some(s) = under.filter(|_| self.drag.is_none()) {
            let lines = stack_lines(g, &s);
            tooltip(g, cv, &lines, mx, my, true);
        }
    }
}

/// 普通格子：左键整叠，右键一半或一个。
fn click(slot: &mut Option<Stack>, carried: &mut Option<Stack>, right: bool) {
    match (*carried, *slot) {
        (None, Some(s)) => *carried = sim::item::take(slot, if right { s.count.div_ceil(2) } else { s.count }),
        (Some(c), s) if s.is_none_or(|s| s.same(&c)) => {
            let n = if right { 1 } else { c.count };
            let left = sim::item::put(slot, Stack { count: n, ..c });
            *carried = c.with(c.count - n + left);
        }
        (Some(_), _) => std::mem::swap(slot, carried),
        _ => {}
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
    angle: f32,
    field: [f32; 4],
}

/// 材料写的名字是不是这件东西。
pub fn matches(need: &str, s: &Stack) -> bool {
    match need.strip_prefix('#') {
        Some("forge:ingots/copper") => s.name() == "copper_ingot",
        Some(t) => sim::rules::rules().tag(t).contains(&s.id),
        None => s.name() == need,
    }
}

/// 写着这个名字的材料可以是哪些东西。
pub fn choices(need: &str) -> Vec<Stack> {
    match need.strip_prefix('#') {
        Some("forge:ingots/copper") => Stack::named("copper_ingot", 1).into_iter().collect(),
        Some(t) => sim::rules::rules().tag(t).iter().map(|&i| Stack::new(i, 1)).collect(),
        None => Stack::named(need, 1).into_iter().collect(),
    }
}

fn enough(inv: &Inventory, need: &(String, u32)) -> bool {
    inv.items.iter().flatten().filter(|s| matches(&need.0, s)).map(|s| s.count as u32).sum::<u32>() >= need.1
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
    pub fn new(pos: IVec3, g: &Gui) -> Self {
        let mut p = Self { pos, search: Edit::new("", 50), list: Vec::new(), scroll: 0.0, scrolling: false, pick: None, st: St::Idle, hold: false, ready: false, angle: 0.0, field: [0.0; 4] };
        p.search.focus();
        p.refresh(g);
        p
    }

    fn refresh(&mut self, g: &Gui) {
        let want = self.search.text().to_lowercase();
        let ok = |id: BlockId| want.is_empty() || g.item_name(id).to_lowercase().contains(&want) || sim::item::name(id).contains(&want);
        self.list = (0..data().prints.len()).filter(|&i| ok(data().prints[i].id)).collect();
        self.scroll = 0.0;
    }

    fn corner(g: &Gui) -> [f32; 2] {
        [((g.size.0 - 312.0) / 2.0).floor(), ((g.size.1 - 151.0) / 2.0).floor()]
    }

    /// 还能往下滚几行。
    fn rows(&self) -> usize {
        self.list.len().div_ceil(6).saturating_sub(7)
    }

    fn first(&self) -> usize {
        (self.scroll * self.rows() as f32 + 0.5) as usize * 6
    }

    fn hover(&self, g: &Gui) -> Option<usize> {
        let [l, t] = Self::corner(g);
        let (x, y) = (g.mouse.0 - l - 8.0, g.mouse.1 - t - 17.0);
        if !(0.0..108.0).contains(&x) || !(0.0..126.0).contains(&y) {
            return None;
        }
        self.list.get(self.first() + (y / 18.0) as usize * 6 + (x / 18.0) as usize).copied()
    }

    fn on_button(g: &Gui) -> bool {
        let [l, t] = Self::corner(g);
        let (x, y) = (g.mouse.0 - l - 256.0, g.mouse.1 - t - 115.0);
        (0.0..46.0).contains(&x) && (0.0..20.0).contains(&y)
    }

    fn slide(&mut self, g: &Gui) {
        let top = Self::corner(g)[1] + 18.0;
        self.scroll = ((g.mouse.1 - top - 7.5) / (112.0 - 15.0)).clamp(0.0, 1.0);
    }

    fn input(&mut self, g: &Gui, inv: &mut Inventory, e: In, now: f64, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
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
                        out.push(Out::Sound("guns.crafting_item_selected"));
                    }
                } else if Self::on_button(g) && self.ready && self.st == St::Idle && self.pick.is_some() {
                    (self.st, self.hold) = (St::Make(now), true);
                    out.push(Out::Craft(self.pos, true));
                }
            }
            In::Up(0) => (self.scrolling, self.hold) = (false, false),
            In::Key(code, text, shift, ctrl) => {
                if let Reply::Copy(s) | Reply::Cut(s) = self.search.key(code, text, shift, ctrl, paste) {
                    out.push(Out::Copy(s));
                }
            }
            In::Commit(s) => {
                self.search.preedit.clear();
                self.search.insert(s);
            }
            In::Preedit(s) => self.search.preedit = s.into(),
            _ => {}
        }
        if self.search.text() != was {
            self.refresh(g);
        }
    }

    fn frame(&mut self, inv: &mut Inventory, now: f64, dt: f64, at: Option<At>, out: &mut Vec<Out>) {
        self.angle = (self.angle + dt as f32 * 36.0) % 3600.0;
        if !matches!(at, Some(At::Idle | At::Crafting)) {
            out.push(Out::Close);
        }
        let p = self.pick.map(|i| &data().prints[i]);
        self.ready = p.is_some_and(|p| p.need.iter().all(|n| enough(inv, n)));
        match self.st {
            St::Make(_) if !self.hold || !self.ready => {
                self.st = St::Idle;
                out.push(Out::Craft(self.pos, false));
            }
            St::Make(t) if now - t >= making(p.unwrap().id) => {
                let p = p.unwrap();
                for (n, c) in &p.need {
                    let mut left = *c;
                    for s in &mut inv.items {
                        if left > 0 && s.is_some_and(|s| matches(n, &s)) {
                            left -= sim::item::take(s, left.min(255) as u8).map_or(0, |s| s.count as u32);
                        }
                    }
                }
                let mut left = p.count;
                while left > 0 {
                    let one = Stack::new(p.id, left.min(Stack::new(p.id, 1).max() as u32) as u8);
                    left -= one.count as u32;
                    let over = inv.add(one, false);
                    out.extend(one.with(over).map(|s| Out::Spill(self.pos, s)));
                }
                (self.st, self.hold) = (St::Done(now), false);
                out.push(Out::Craft(self.pos, false));
                out.push(Out::Sound("guns.crafting_completed"));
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

    fn draw_model(&mut self, g: &Gui, paint: &mut Paint, size: (f32, f32), now: f64) {
        darken(paint, size);
        let [l, t] = Self::corner(g);
        let k = 1.0 / 328.0;
        let window = [l + 151.0, t + 23.0, l + 300.0, t + 98.0];
        paint.back(look::texture("guns/textures/gui/craftnew"), false, &quad(window, [151.0 * k, 23.0 * k, 300.0 * k, 98.0 * k], size, WHITE, WHITE));
        let cool = self.cooling(now);
        if let Some(c) = cool {
            let green = |a: f32| [0.0, 1.0, 0.0, 1.0 - (1.0 - a / 255.0 * (1.0 - c)).powf(1.6)];
            paint.back(look::white(), false, &quad(window, ALL, size, green(32.0), green(96.0)));
            let i = (c * 36.0).min(35.0) as u32;
            let (u, v) = ((i % 6) as f32 / 6.0, (i / 6) as f32 / 6.0);
            paint.back(look::texture("guns/textures/gui/glow_outline"), false, &quad([l + 139.0, t - 30.0, l + 314.0, t + 145.0], [u, v, u + 1.0 / 6.0, v + 1.0 / 6.0], size, WHITE, WHITE));
        }
        let Some(p) = self.pick.map(|i| &data().prints[i]).filter(|p| view::is_solid(p.id)) else { return };
        let zoom = 1.0 + cool.map_or(0.0, |c| 0.2 * ((c * 2.0 + 1.0) * std::f32::consts::PI).sin());
        let root = Mat4::from_translation(Vec3::new(l + 230.0, (g.size.1 / 2.0).floor() - 18.0 + (self.angle * std::f32::consts::PI * 0.02).cos() * 2.0, 100.0))
            * spin(-30.0, 150.0)
            * Mat4::from_scale(Vec3::splat(zoom))
            * Mat4::from_rotation_y((self.angle - 90.0).to_radians())
            * Mat4::from_scale(Vec3::new(80.0, -80.0, 80.0));
        show(paint, &Stack::new(p.id, 1), root, None);
    }

    fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &Inventory, now: f64, at: Option<At>) {
        let [l, t] = Self::corner(g);
        let sheet = tex(g, "craftnew");
        let hover = self.hover(g);
        if let Some(r) = sheet {
            // 中间空出预览窗：立体的枪在下面
            for [x0, y0, x1, y1] in [[0.0, 0.0, 312.0, 23.0], [0.0, 23.0, 151.0, 98.0], [300.0, 23.0, 312.0, 98.0], [0.0, 98.0, 312.0, 151.0]] {
                cv.blit_sub(r, l + x0, t + y0, x1 - x0, y1 - y0, x0, y0, x1 - x0, y1 - y0, 0xFFFF_FFFF);
            }
        }
        self.field = [l + 46.0, t + 6.0, 89.0, 9.0];
        self.search.draw_bare(g, cv, [l + 42.0, t + 6.0, 89.0, 9.0], true, "");
        let s = if self.rows() > 0 { "scroller" } else { "scroller_disabled" };
        if let Some(r) = g.sprite(&format!("container/creative_inventory/{s}")) {
            cv.blit(r, l + 121.0, t + 18.0 + (109.0 * self.scroll).floor(), 12.0, 15.0);
        }
        let first = self.first();
        for (k, &i) in self.list.iter().skip(first).take(42).enumerate() {
            let (x, y) = (l + 9.0 + (k % 6) as f32 * 18.0, t + 18.0 + (k / 6) as f32 * 18.0);
            g.item(cv, Stack::new(data().prints[i].id, 1), x, y, 0.0);
            if hover == Some(i) {
                cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
            }
        }
        let pick = self.pick.map(|i| &data().prints[i]);
        let mut tip = hover.map(|i| Stack::new(data().prints[i].id, 1));
        for (k, n) in pick.iter().flat_map(|p| &p.need).enumerate() {
            let (x, y) = (l + 151.0 + (k % 5) as f32 * 18.0, t + 108.0 + (k / 5) as f32 * 18.0);
            if !enough(inv, n)
                && let Some(r) = sheet
            {
                cv.blit_sub(r, x - 1.0, y - 1.0, 18.0, 18.0, 48.0, 151.0, 18.0, 18.0, 0xFFFF_FFFF);
            }
            let all = choices(&n.0);
            let Some(s) = all.get((now / 1000.0) as usize % all.len().max(1)) else { continue };
            g.item(cv, Stack { count: 1, ..*s }, x, y, 0.0);
            g.count(cv, n.1.min(255) as u8, x, y, 0xFFFF_FFFF);
            let (mx, my) = (g.mouse.0 - x, g.mouse.1 - y);
            if (-1.0..17.0).contains(&mx) && (-1.0..17.0).contains(&my) {
                cv.fill(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
                tip = Some(*s);
            }
        }
        if let Some(p) = pick.filter(|p| !view::is_solid(p.id)) {
            let r = g.icons.item(p.id, g.scale * 3, &mut g.atlas);
            cv.blit(r, l + 201.0, t + 36.0, 48.0, 48.0);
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

        let over = Self::on_button(g);
        let making = matches!(self.st, St::Make(_));
        let live = self.ready && (self.st == St::Idle || making) && matches!(at, Some(At::Idle | At::Crafting));
        let v = if !live { 72.0 } else if making { 52.0 } else if over { 92.0 } else { 32.0 };
        let (x, y) = (l + 256.0, t + 115.0);
        if let Some(r) = tex(g, "buttons") {
            // 九宫格压成两半：46 宽正好不用拉
            cv.blit_sub(r, x, y, 23.0, 20.0, 0.0, v, 23.0, 20.0, 0xFFFF_FFFF);
            cv.blit_sub(r, x + 23.0, y, 23.0, 20.0, 25.0, v, 23.0, 20.0, 0xFFFF_FFFF);
        }
        if done > 0.0 {
            cv.fill(x, y + 20.0 - (20.0 * done).floor(), x + 46.0, y + 20.0, -2_147_434_496i32 as u32);
        }
        let text = g.tr("label.pointblank.craft");
        let w = g.text_width(&text);
        g.text(cv, &text, x + 23.0 - (w / 2.0).floor(), y + 6.0, if live { 0xFFFF_FFFF } else { 0xFFA0_A0A0 }, true);
        let (mx, my) = g.mouse;
        if let Some(s) = tip {
            let lines = stack_lines(g, &s);
            tooltip(g, cv, &lines, mx, my, true);
        } else if over && !making {
            let line = g.tr("message.pointblank.press_and_hold_to_craft");
            tooltip(g, cv, &[(line, 0xFFFF_FFFF)], mx, my, false);
        }
    }
}

// ---- 拿着枪时的画面 ----

fn outlined(g: &mut Gui, cv: &mut Canvas, s: &str, x: f32, y: f32, color: u32) {
    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
        g.text(cv, s, x + dx, y + dy, 0xFF00_0000, false);
    }
    g.text(cv, s, x, y, color, false);
}

/// 快捷栏旁边的弹药数；target = 准星指着能右键的方块，提示按哪个键。
pub fn hud(guns: &Guns, g: &mut Gui, cv: &mut Canvas, inv: &Inventory, use_key: Option<&str>) {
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
        let x = if left { cx - 97.0 - w - if inv.offhand.is_some() { 29.0 } else { 0.0 } } else { cx + 97.0 };
        if let Some(r) = tex(g, "ammo") {
            panel(cv, r, x, y, w, 22.0);
        }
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
fn panel(cv: &mut Canvas, r: crate::gui::atlas::Rect, x: f32, y: f32, w: f32, h: f32) {
    let bx = 18f32.min((w / 2.0).floor());
    let xs = [(0.0, bx, 0.0, bx), (bx, w - 2.0 * bx, 18.0, 124.0), (w - bx, bx, 160.0 - bx, bx)];
    let ys = [(0.0, 4.0, 0.0, 4.0), (4.0, h - 8.0, 4.0, 24.0), (h - 4.0, 4.0, 28.0, 4.0)];
    for (dx, dw, u, uw) in xs {
        for (dy, dh, v, vh) in ys {
            if dw > 0.0 {
                cv.blit_sub(r, x + dx, y + dy, dw, dh, u, v, uw, vh, 0xFFFF_FFFF);
            }
        }
    }
}

/// 能双持的枪图标右上角的小 A。
pub fn badge(g: &mut Gui, cv: &mut Canvas, id: BlockId, x: f32, y: f32) {
    if !gun_of(id).is_some_and(|g| g.dual) {
        return;
    }
    cv.fill(x + 10.0, y, x + 16.0, y + 6.0, -736_178i32 as u32);
    cv.fill(x + 10.5, y + 0.5, x + 15.5, y + 5.5, -652_994_528i32 as u32);
    // 半大的字：画布缩一半再画
    cv.scale *= 0.5;
    g.text(cv, "A", (x + 11.6) * 2.0, (y + 1.2) * 2.0, -3_656i32 as u32, false);
    cv.scale *= 2.0;
}

/// 拿着枪时要按交互键才能用的方块。
pub fn usable(id: BlockId) -> bool {
    use sim::level::{Kind, kind};
    let k = kind(id);
    let tag = |t: &str| world::blocks::reg().tag(id, t);
    sim::level::slot_count(id) > 0
        || matches!(k, Kind::CraftingTable | Kind::Stonecutter | Kind::Anvil | Kind::EnderChest | Kind::Sign | Kind::Bed)
        || world::blocks::reg().block(id).name == "printer"
        || world::blocks::reg().block(id).name == "lever"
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

// ---- 说明文字 ----

/// 物品说明（GunItem / AttachmentItem 的 appendHoverText）。
pub fn lines(g: &Gui, s: &Stack, out: &mut Vec<(String, u32)>) {
    const GOLD: u32 = 0xFFFF_AA00;
    const AQUA: u32 = 0xFF00_AAAA;
    const RED: u32 = 0xFFFF_5555;
    const GRAY: u32 = 0xFFAA_AAAA;
    let Some(d) = def(s.id) else { return };
    let tr = |k: &str| g.tr(k);
    if let Some(gun) = &d.gun {
        let b = stack::build(s);
        if let Some(m) = b.mode() {
            let dmg = b.shot().map_or(m.damage, |(_, s)| s.power as f64);
            out.push((format!("{}: {dmg:.2}", tr("label.pointblank.damage")), GRAY));
            out.push((format!("{}: {:.0}", tr("label.pointblank.rpm"), m.rpm), GRAY));
        }
        let ammo: Vec<String> = b.rounds().into_iter().filter_map(data::named).map(|d| g.item_name(d.id)).collect();
        out.push((format!("{}: ", tr("label.pointblank.ammo")), GRAY));
        out.extend(ammo.into_iter().map(|n| (format!("§o  {n}"), RED)));
        if gun.dual {
            out.push((format!("§o{}", tr("label.pointblank.akimbo")), GOLD));
            out.push((format!("§o{}", tr("label.pointblank.offhandCapable")), AQUA));
        }
    }
    if let Some(p) = &d.part {
        if let Some(a) = &p.about {
            out.push((tr(a), GRAY));
        }
        feature_lines(g, d, out);
    }
    if stands(s) {
        if g.shift {
            let b = stack::build(s);
            let fit: Vec<&data::Def> = data().defs.iter().filter(|d| b.fits(d)).collect();
            out.push((format!("{}:", tr("label.pointblank.compatibleAttachments")), AQUA));
            // 太多就几个一行
            for l in fit.chunks(fit.len().div_ceil(14).max(1)) {
                let l: Vec<String> = l.iter().map(|d| g.item_name(d.id)).collect();
                out.push((format!("  {}", l.join("、")), GRAY));
            }
        } else {
            out.push((format!("§o{}", tr("message.pointblank.holdShiftForCompatibleAttachments")), AQUA));
        }
    }
}

fn feature_lines(g: &Gui, d: &data::Def, out: &mut Vec<(String, u32)>) {
    const GREEN: u32 = 0xFF55_FF55;
    let f = &d.feats;
    let mut add = |key: &str, rest: String| out.push((format!("{} {rest}", g.tr(&format!("description.pointblank.{key}"))), GREEN));
    if let Some(p) = &f.pip {
        add("enablesPipWithZoom", format!("{:.0}%", p.zoom * 100.0));
    } else if let Some((_, a)) = &f.aiming {
        add("enablesAimingWithZoom", format!("{:.0}%", a.0 * 100.0));
    }
    let percent = |v: f64| format!("{:.0}%", (v - 1.0).abs() * 100.0);
    let of = |x: &Option<(Cond, f64)>| x.as_ref().map(|x| x.1).filter(|v| (v - 1.0).abs() > 1e-6);
    if let Some(v) = of(&f.recoil) {
        add(if v < 1.0 { "reducesRecoil" } else { "increasesRecoil" }, percent(v));
    }
    if let Some(v) = of(&f.accuracy) {
        add(if v < 1.0 { "reducesAccuracy" } else { "increasesAccuracy" }, percent(v));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 装上、拆下配件，列跟着变；拆下来的东西原样回来。
    #[test]
    fn swap_parts() {
        let gun = Stack::named("m16a1", 1).unwrap();
        let mut held = gun;
        let mut p = Parts::new();
        let cols = p.cols(&held);
        assert_eq!(cols.len(), 1);
        let mut out = Vec::new();
        let kit = Stack::named("m16a3kit", 1).unwrap();
        assert!(Parts::accepts(&stack::build(&held), &cols[0], kit.id));
        p.put(&mut held, &cols[0], 0, kit, 0.0, &mut out);
        let cols = p.cols(&held);
        assert!(cols.len() > 1 && cols[0].cells[0].as_ref().is_some_and(|c| c.2 == Some(1)));
        let acog = Stack::named("acog", 1).unwrap();
        assert!(Parts::accepts(&stack::build(&held), &cols[1], acog.id));
        p.put(&mut held, &cols[1], 1, acog, 0.0, &mut out);
        let cols = p.cols(&held);
        assert!(!Parts::accepts(&stack::build(&held), &cols[1], acog.id));
        assert_eq!(p.pull(&mut held, &cols[1], 1, 0.0, &mut out).map(|s| s.name()), Some("acog"));
        let cols = p.cols(&held);
        p.pull(&mut held, &cols[0], 0, 0.0, &mut out);
        assert_eq!(held, gun);
    }

    /// 打印机的每条配方都认得出材料。
    #[test]
    fn prints() {
        assert!(data().prints.len() > 100);
        for p in &data().prints {
            assert!(!p.need.is_empty() && p.need.len() <= 10);
            for (n, _) in &p.need {
                assert!(!choices(n).is_empty(), "{n}");
            }
        }
    }
}
