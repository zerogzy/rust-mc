//! 家具的三个整页界面：给邮箱、门铃起名（EditStringScreen），给门垫画画（DoorMatScreen），电脑（computer.rs）。

use glam::IVec3;
use sim::furniture::bench::NAME;
use sim::furniture::{MAT_COLORS, MAT_H, MAT_W};
use sim::level::{Kind, Level, kind};
use winit::keyboard::KeyCode;
use world::BlockId;

use super::computer::Computer;
use super::{Do, icon, inside};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::{Edit, Reply};
use crate::gui::screen::tooltip;
use crate::guns::ui::{In, Out};

const WHITE: u32 = 0xFFFF_FFFF;

pub enum HomePage {
    Name(Name),
    Paint(Paint),
    Computer(Computer),
    Text(super::text::TextPage),
    IeRs(super::iecfg::RsConfig),
    IeMif(super::mif::MifGui),
    Cc(Box<super::cc::CcPage>),
}

impl HomePage {
    pub fn pos(&self) -> IVec3 {
        match self {
            HomePage::Name(n) => n.pos,
            HomePage::Paint(p) => p.pos,
            HomePage::Computer(c) => c.pos,
            HomePage::Text(t) => t.pos,
            HomePage::IeRs(r) => r.pos,
            HomePage::IeMif(m) => m.pos,
            HomePage::Cc(c) => c.pos,
        }
    }

    /// 那格还是不是这个界面该管的东西。
    pub fn fits(&self, id: BlockId) -> bool {
        let k = kind(id);
        match self {
            HomePage::Name(_) => matches!(k, Kind::MailBox | Kind::Doorbell),
            HomePage::Paint(_) => k == Kind::Mat,
            HomePage::Computer(_) => k == Kind::Computer && world::blocks::reg().is(id, "powered", "true"),
            HomePage::Text(_) => super::text::TextPage::fits(id),
            HomePage::IeRs(_) => super::iecfg::RsConfig::fits(id),
            HomePage::IeMif(_) => super::mif::MifGui::fits(id),
            HomePage::Cc(c) => c.pocket || sim::tech::tk(id) == sim::tech::Tk::Computer,
        }
    }

    pub fn input(&mut self, g: &Gui, e: In, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        match self {
            HomePage::Name(n) => n.input(g, e, paste, out),
            HomePage::Paint(p) => p.input(g, e, out),
            HomePage::Computer(c) => c.input(g, e, out),
            HomePage::Text(t) => t.input(g, e, paste, out),
            HomePage::IeRs(r) => r.input(g, e, out),
            HomePage::IeMif(m) => m.input(g, e, out),
            HomePage::Cc(c) => c.input(g, e, paste, out),
        }
    }

    pub fn typing(&self) -> Option<[f32; 4]> {
        match self {
            HomePage::Name(n) => Some(n.field),
            HomePage::Text(t) => Some(t.field),
            _ => None,
        }
    }

    pub fn frame(&mut self, lv: &Level, get: &dyn Fn(IVec3) -> BlockId, time: f64, dt: f64, out: &mut Vec<Out>) {
        match self {
            HomePage::Computer(c) => c.frame(lv, get, time, dt, out),
            HomePage::IeRs(r) => r.frame(lv, get),
            HomePage::IeMif(m) => m.frame(lv),
            HomePage::Cc(c) => c.frame(dt),
            _ => {}
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let (w, h) = g.size;
        cv.gradient(0.0, 0.0, w, h, 0xC010_1010, 0xD010_1010);
        match self {
            HomePage::Name(n) => n.draw(g, cv),
            HomePage::Paint(p) => p.draw(g, cv),
            HomePage::Computer(c) => c.draw(g, cv),
            HomePage::Text(t) => t.draw(g, cv),
            HomePage::IeRs(r) => r.draw(g, cv),
            HomePage::IeMif(m) => m.draw(g, cv),
            HomePage::Cc(c) => c.draw(g, cv),
        }
    }
}

/// 居中的一块 w × h 的左上角。
pub fn center(g: &Gui, w: f32, h: f32) -> [f32; 2] {
    [((g.size.0 - w) / 2.0).floor(), ((g.size.1 - h) / 2.0).floor()]
}

// ---------------- 起名 ----------------

const NAME_W: f32 = 160.0;
const NAME_H: f32 = 72.0;

pub struct Name {
    pub pos: IVec3,
    title: &'static str,
    edit: Edit,
    field: [f32; 4],
}

impl Name {
    pub fn new(pos: IVec3, id: BlockId) -> Self {
        let title = if kind(id) == Kind::Doorbell { "furniture.set_doorbell_name" } else { "furniture.set_mailbox_name" };
        Self { pos, title, edit: Edit::new("", NAME), field: [0.0; 4] }
    }

    /// 输入框、取消、完成。
    fn parts(g: &Gui) -> [[f32; 4]; 3] {
        let [x, y] = center(g, NAME_W, NAME_H);
        let half = (NAME_W - 12.0) / 2.0 - 2.0;
        [[x + 6.0, y + 20.0, NAME_W - 12.0, 20.0], [x + 6.0, y + 45.0, half, 20.0], [x + NAME_W / 2.0 + 2.0, y + 45.0, half, 20.0]]
    }

    fn valid(&self) -> bool {
        !self.edit.text().trim().is_empty()
    }

    fn done(&self, out: &mut Vec<Out>) {
        if self.valid() {
            out.extend([Out::Home(Do::Name(self.pos, self.edit.text().trim().to_string())), Out::Close]);
        }
    }

    fn input(&mut self, g: &Gui, e: In, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        match e {
            In::Down(0, _) => {
                let at = [g.mouse.0, g.mouse.1];
                let [_, no, yes] = Self::parts(g);
                if inside(no, at) {
                    out.extend([Out::Sound("ui.button.click"), Out::Close]);
                } else if inside(yes, at) && self.valid() {
                    out.push(Out::Sound("ui.button.click"));
                    self.done(out);
                }
            }
            In::Key(KeyCode::Enter | KeyCode::NumpadEnter, ..) => self.done(out),
            In::Key(code, text, shift, ctrl) => {
                if let Reply::Copy(t) | Reply::Cut(t) = self.edit.key(code, text, shift, ctrl, paste) {
                    out.push(Out::Copy(t));
                }
            }
            In::Commit(s) => self.edit.insert(s),
            In::Preedit(s) => self.edit.preedit = s.into(),
            _ => {}
        }
    }

    fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let [x, y] = center(g, NAME_W, NAME_H);
        if let Some(r) = g.tex("furniture/gui/sprites/window") {
            cv.nine_slice(r, x, y, NAME_W, NAME_H, [4.0; 4], WHITE, false);
        }
        let s = g.tr(self.title);
        g.text(cv, &s, x + 6.0, y + 7.0, 0xFF40_4040, false);
        let [f, no, yes] = Self::parts(g);
        self.field = f;
        self.edit.draw(g, cv, f, true, "");
        let (a, b) = (g.tr("gui.cancel"), g.tr("gui.done"));
        g.button(cv, &a, no);
        if self.valid() {
            g.button(cv, &b, yes);
        } else {
            let [x, y, w, h] = yes;
            if let Some(r) = g.sprite("widget/button_disabled") {
                cv.nine_slice(r, x, y, w, h, [3.0; 4], WHITE, false);
            }
            let tw = g.text_width(&b);
            g.text(cv, &b, x + ((w - tw) / 2.0).floor(), y + 6.0, 0xFFA0_A0A0, true);
        }
    }
}

// ---------------- 画门垫 ----------------

const W: f32 = 134.0;
const H: f32 = 103.0;

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Pencil,
    Eraser,
    Fill,
}

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Preset(i32),
    Color(u8),
    Tool(Tool),
    Save,
}

pub struct Paint {
    pub pos: IVec3,
    image: Vec<u8>,
    tool: Tool,
    color: u8,
    preset: i32,
    painting: bool,
}

/// 现成的图案。
fn presets() -> &'static Vec<Vec<u8>> {
    static P: std::sync::LazyLock<Vec<Vec<u8>>> = std::sync::LazyLock::new(|| {
        let l: Vec<Vec<u8>> = serde_json::from_slice(assets::extra("furniture_mats.json").unwrap_or(b"[]")).expect("门垫的图案坏了");
        if l.is_empty() { vec![vec![0; MAT_W * MAT_H]] } else { l }
    });
    &P
}

impl Paint {
    pub fn new(pos: IVec3) -> Self {
        Self { pos, image: vec![0; MAT_W * MAT_H], tool: Tool::Pencil, color: 1, preset: 0, painting: false }
    }

    fn buttons([x, y]: [f32; 2]) -> Vec<(Button, [f32; 4])> {
        let mut b = vec![(Button::Preset(-1), [x + W / 2.0 - 65.0, y + 14.0, 20.0, 20.0]), (Button::Preset(1), [x + W / 2.0 + 45.0, y + 14.0, 20.0, 20.0])];
        b.extend((1..MAT_COLORS.len()).map(|i| (Button::Color(i as u8), [x + (i as f32 - 1.0) * 8.0 + 7.0, y + 65.0, 8.0, 8.0])));
        b.extend([(Tool::Pencil, 6.0), (Tool::Eraser, 29.0), (Tool::Fill, 52.0)].map(|(t, dx)| (Button::Tool(t), [x + dx, y + 77.0, 20.0, 20.0])));
        b.push((Button::Save, [x + 75.0, y + 77.0, 53.0, 20.0]));
        b
    }

    /// 在鼠标下面那一格画一笔。
    fn paint(&mut self, [ox, oy]: [f32; 2], at: [f32; 2], first: bool) -> bool {
        if !inside([ox + 39.0, oy + 4.0, MAT_W as f32 * 4.0, MAT_H as f32 * 4.0], at) {
            return false;
        }
        let (x, y) = (((at[0] - ox - 39.0) / 4.0) as usize, ((at[1] - oy - 4.0) / 4.0) as usize);
        match self.tool {
            Tool::Pencil => self.image[y * MAT_W + x] = self.color,
            Tool::Eraser => self.image[y * MAT_W + x] = 0,
            Tool::Fill => self.fill(x, y),
        }
        self.painting = first && self.tool != Tool::Fill || self.painting;
        true
    }

    /// 连成一片的同色都换掉。
    fn fill(&mut self, x: usize, y: usize) {
        let old = self.image[y * MAT_W + x];
        if old == self.color {
            return;
        }
        let mut todo = vec![(x, y)];
        while let Some((x, y)) = todo.pop() {
            if x >= MAT_W || y >= MAT_H || self.image[y * MAT_W + x] != old {
                continue;
            }
            self.image[y * MAT_W + x] = self.color;
            todo.extend([(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)]);
        }
    }

    fn input(&mut self, g: &Gui, e: In, out: &mut Vec<Out>) {
        let (o, at) = (center(g, W, H), [g.mouse.0, g.mouse.1]);
        match e {
            In::Move if self.painting => {
                self.paint(o, at, false);
            }
            In::Up(0) => self.painting = false,
            In::Down(0, _) => {
                if self.paint(o, at, true) {
                    return;
                }
                let Some((b, _)) = Self::buttons(o).into_iter().find(|b| inside(b.1, at)) else { return };
                out.push(Out::Sound("ui.button.click"));
                match b {
                    Button::Preset(d) => {
                        self.preset += d;
                        self.image.clone_from(&presets()[self.preset.rem_euclid(presets().len() as i32) as usize]);
                    }
                    Button::Color(c) => self.color = c,
                    Button::Tool(t) => self.tool = t,
                    Button::Save => out.extend([Out::Home(Do::Paint(self.pos, self.image.clone())), Out::Close]),
                }
            }
            _ => {}
        }
    }

    fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let o = center(g, W, H);
        let [x, y] = o;
        let at = [g.mouse.0, g.mouse.1];
        if let Some(r) = g.tex("furniture/gui/container/door_mat") {
            cv.blit_sub(r, x, y, W, H, 0.0, 0.0, W, H, WHITE);
        }
        for (i, &c) in self.image.iter().enumerate().filter(|c| *c.1 > 0) {
            let (px, py) = (x + 39.0 + (i % MAT_W) as f32 * 4.0, y + 4.0 + (i / MAT_W) as f32 * 4.0);
            cv.fill(px, py, px + 4.0, py + 4.0, 0xFF00_0000 | MAT_COLORS[c as usize & 15]);
        }
        let mut tip = None;
        for (b, r) in Self::buttons(o) {
            let over = inside(r, at);
            let [bx, by, w, h] = r;
            match b {
                Button::Color(i) => {
                    let c = 0xFF00_0000 | MAT_COLORS[i as usize];
                    cv.fill(bx, by, bx + w, by + h, if over || self.color == i { WHITE } else { c });
                    cv.fill(bx + 1.0, by + 1.0, bx + w - 1.0, by + h - 1.0, c);
                }
                Button::Save => {
                    let s = g.tr("furniture.save");
                    g.button(cv, &s, r);
                }
                Button::Preset(_) | Button::Tool(_) => {
                    let on = over || b == Button::Tool(self.tool);
                    if let Some(s) = g.sprite(if on { "widget/button_highlighted" } else { "widget/button" }) {
                        cv.nine_slice(s, bx, by, w, h, [3.0; 4], WHITE, false);
                    }
                    let uv = match b {
                        Button::Preset(-1) => [0.0, 20.0],
                        Button::Preset(_) => [10.0, 20.0],
                        Button::Tool(Tool::Pencil) => [30.0, 10.0],
                        Button::Tool(Tool::Eraser) => [40.0, 10.0],
                        _ => [50.0, 10.0],
                    };
                    icon(g, cv, bx + 5.0, by + 5.0, uv);
                    if let (Button::Preset(d), true) = (b, over) {
                        tip = Some(if d < 0 { "furniture.previous_preset" } else { "furniture.next_preset" });
                    }
                }
            }
        }
        if let Some(k) = tip {
            let s = g.tr(k);
            tooltip(g, cv, &[(s, WHITE)], at[0], at[1], false);
        }
    }
}
