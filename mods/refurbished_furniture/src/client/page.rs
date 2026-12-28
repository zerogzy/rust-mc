//! 三个整页界面：给邮箱、门铃起名（EditStringScreen），给门垫画画（DoorMatScreen），电脑（computer.rs）。
//! [`PageScreen`] 把它们接到引擎的界面接口上：输入先排着，画的时候才有字宽可量，那时处理。

use modapi::IVec3;
use modapi::client::key::{KeyInput, Mods};
use modapi::client::screen::{Screen, ScreenCtx, Screens};
use modapi::client::{GuiGraphics, MOUSE_LEFT};
use std::time::Instant;

use super::computer::Computer;
use super::note::keys;
use super::ui::{Canvas, Edit, Gui, In, Out, Pen};
use super::{Shared, gui_tex, icon, inside};
use crate::bench::{MAT_COLORS, MAT_H, MAT_W, NAME};
use crate::net::{Ask, Page};
use crate::table::MATS;

const WHITE: u32 = 0xFFFF_FFFF;

enum Inner {
    Name(Name),
    Paint(Paint),
    Computer(Computer),
}

pub struct PageScreen {
    app: Shared,
    screens: Screens,
    inner: Inner,
    queue: Vec<((f32, f32), In)>,
    at: (f32, f32),
    mods: Mods,
    field: Option<[f32; 4]>,
    last: Instant,
}

impl PageScreen {
    pub fn new(app: Shared, screens: Screens, page: Page, pos: IVec3) -> Self {
        let inner = match page {
            Page::Computer => Inner::Computer(Computer::new(pos)),
            Page::Mat => Inner::Paint(Paint::new(pos)),
            Page::Mailbox => Inner::Name(Name::new(pos, "gui.refurbished_furniture.set_mailbox_name")),
            Page::Doorbell => Inner::Name(Name::new(pos, "gui.refurbished_furniture.set_doorbell_name")),
        };
        Self { app, screens, inner, queue: Vec::new(), at: (0.0, 0.0), mods: Mods::default(), field: None, last: Instant::now() }
    }

    fn push(&mut self, e: In) -> bool {
        self.queue.push((self.at, e));
        true
    }
}

impl Screen for PageScreen {
    fn id(&self) -> &str {
        match self.inner {
            Inner::Name(_) => "refurbished_furniture:name",
            Inner::Paint(_) => "refurbished_furniture:door_mat",
            Inner::Computer(_) => "refurbished_furniture:computer",
        }
    }
    fn init(&mut self, _: &mut ScreenCtx) {}
    fn is_pause_screen(&self) -> bool {
        false
    }
    fn draws_background(&self) -> bool {
        true
    }
    fn render(&mut self, g: &mut dyn GuiGraphics, mx: i32, my: i32, _: f32) {
        let dt = self.last.elapsed().as_secs_f64();
        self.last = Instant::now();
        let mut out = Vec::new();
        let pen = Pen::new(g);
        let (mut gui, mut cv) = pen.split(self.at, self.mods.shift, self.mods.ctrl);
        for (at, e) in std::mem::take(&mut self.queue) {
            gui.mouse = at;
            match &mut self.inner {
                Inner::Name(n) => n.input(&gui, e, &mut out),
                Inner::Paint(p) => p.input(&gui, e, &mut out),
                Inner::Computer(c) => c.input(&gui, e, &mut out),
            }
        }
        gui.mouse = (mx as f32, my as f32);
        let mut a = self.app.lock();
        match &mut self.inner {
            Inner::Name(n) => {
                n.draw(&gui, &mut cv);
                self.field = Some(n.field);
            }
            Inner::Paint(p) => {
                p.input(&gui, In::Move, &mut out);
                p.draw(&gui, &mut cv);
            }
            Inner::Computer(c) => {
                a.computer = Some(c.pos);
                c.frame(&a.devices, a.day_time, dt, &mut out);
                // 截图自测：开好机以后点开一个程序
                if c.ready()
                    && let Some(i) = a.program.take()
                {
                    let [x, y] = center(&gui, 256.0, 150.0);
                    gui.mouse = (x + 30.0 + i as f32 * 46.0, y + 30.0);
                    c.input(&gui, In::Down, &mut out);
                }
                c.draw(&gui, &mut cv);
                // 停电、拆了、走远了
                if a.computer_gone {
                    out.push(Out::Close);
                }
            }
        }
        for o in out {
            match o {
                Out::Click => self.screens.play_down_sound(),
                Out::Sound(n) => a.actions.play_sound("ui", n, None, 1.0, 1.0),
                Out::Copy(s) => self.screens.set_clipboard(s),
                Out::Ask(m) => {
                    if let Some(ask) = &a.ask {
                        ask.send_to_server(m);
                    }
                }
                Out::Close => self.screens.close(),
            }
        }
    }
    fn key_pressed(&mut self, k: &KeyInput, cx: &mut ScreenCtx) -> bool {
        self.mods = k.mods;
        if k.key == keys::ESCAPE {
            return false;
        }
        let paste = if k.mods.ctrl && k.key == keys::V { (cx.clipboard)() } else { None };
        self.push(In::Key(*k, paste))
    }
    fn key_released(&mut self, k: &KeyInput) -> bool {
        self.mods = k.mods;
        self.push(In::Release(*k))
    }
    fn char_typed(&mut self, ch: char) -> bool {
        self.push(In::Text(ch.into()))
    }
    fn preedit(&mut self, text: &str) {
        self.push(In::Preedit(text.into()));
    }
    fn text_field(&self) -> Option<[i32; 4]> {
        self.field.map(|r| r.map(|v| v as i32))
    }
    fn mouse_clicked(&mut self, x: f64, y: f64, b: i32) -> bool {
        self.at = (x as f32, y as f32);
        b == MOUSE_LEFT && self.push(In::Down)
    }
    fn mouse_released(&mut self, x: f64, y: f64, b: i32) -> bool {
        self.at = (x as f32, y as f32);
        b == MOUSE_LEFT && self.push(In::Up)
    }
    fn mouse_dragged(&mut self, x: f64, y: f64, _: i32, _: f64, _: f64) -> bool {
        self.at = (x as f32, y as f32);
        self.push(In::Move)
    }
    fn mouse_scrolled(&mut self, x: f64, y: f64, dy: f64) -> bool {
        self.at = (x as f32, y as f32);
        self.push(In::Wheel(dy as f32))
    }
    fn removed(&mut self) {
        let mut a = self.app.lock();
        (a.computer, a.computer_gone) = (None, false);
        a.devices.clear();
    }
}

/// 居中的一块 w × h 的左上角。
pub fn center(g: &Gui, w: f32, h: f32) -> [f32; 2] {
    [((g.size.0 - w) / 2.0).floor(), ((g.size.1 - h) / 2.0).floor()]
}

// ---------------- 起名 ----------------

const NAME_W: f32 = 160.0;
const NAME_H: f32 = 72.0;

struct Name {
    pos: IVec3,
    title: &'static str,
    edit: Edit,
    field: [f32; 4],
}

impl Name {
    fn new(pos: IVec3, title: &'static str) -> Self {
        let mut edit = Edit::new("", NAME);
        edit.focus();
        Self { pos, title, edit, field: [0.0; 4] }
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
            out.extend([Out::Ask(Ask::Name { pos: self.pos.to_array(), name: self.edit.text().trim().to_string() }), Out::Close]);
        }
    }

    fn input(&mut self, g: &Gui, e: In, out: &mut Vec<Out>) {
        match e {
            In::Down => {
                let at = [g.mouse.0, g.mouse.1];
                let [_, no, yes] = Self::parts(g);
                if inside(no, at) {
                    out.extend([Out::Click, Out::Close]);
                } else if inside(yes, at) && self.valid() {
                    out.push(Out::Click);
                    self.done(out);
                }
            }
            In::Key(k, _) if matches!(k.key, keys::ENTER | keys::NUMPAD_ENTER) => self.done(out),
            In::Key(k, paste) => out.extend(self.edit.key(&k, paste.as_deref()).map(Out::Copy)),
            In::Text(s) => self.edit.insert(&s),
            In::Preedit(s) => self.edit.preedit(s),
            _ => {}
        }
    }

    fn draw(&mut self, g: &Gui, cv: &mut Canvas) {
        let [x, y] = center(g, NAME_W, NAME_H);
        cv.nine_slice("refurbished_furniture:window", [x, y, NAME_W, NAME_H], 4.0);
        g.text(cv, &g.tr(self.title), x + 6.0, y + 7.0, 0xFF40_4040, false);
        let [f, no, yes] = Self::parts(g);
        self.field = f;
        self.edit.draw(g, f);
        g.button(cv, &g.tr("gui.cancel"), no, true);
        g.button(cv, &g.tr("gui.done"), yes, self.valid());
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

struct Paint {
    pos: IVec3,
    image: Vec<u8>,
    tool: Tool,
    color: u8,
    preset: i32,
    painting: bool,
}

impl Paint {
    fn new(pos: IVec3) -> Self {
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
            In::Up => self.painting = false,
            In::Down => {
                if self.paint(o, at, true) {
                    return;
                }
                let Some((b, _)) = Self::buttons(o).into_iter().find(|b| inside(b.1, at)) else { return };
                out.push(Out::Click);
                match b {
                    Button::Preset(d) => {
                        self.preset += d;
                        self.image.clone_from(&MATS[self.preset.rem_euclid(MATS.len() as i32) as usize]);
                    }
                    Button::Color(c) => self.color = c,
                    Button::Tool(t) => self.tool = t,
                    Button::Save => out.extend([Out::Ask(Ask::Paint { pos: self.pos.to_array(), image: self.image.clone() }), Out::Close]),
                }
            }
            _ => {}
        }
    }

    fn draw(&mut self, g: &Gui, cv: &mut Canvas) {
        let o = center(g, W, H);
        let [x, y] = o;
        let at = [g.mouse.0, g.mouse.1];
        cv.blit(gui_tex!("container/door_mat", 256, 256), x, y, W, H, 0.0, 0.0, WHITE);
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
                Button::Save => g.button(cv, &g.tr("gui.refurbished_furniture.save"), r, true),
                Button::Preset(_) | Button::Tool(_) => {
                    let on = over || b == Button::Tool(self.tool);
                    cv.nine_slice(if on { "minecraft:widget/button_highlighted" } else { "minecraft:widget/button" }, r, 3.0);
                    let uv = match b {
                        Button::Preset(-1) => [0.0, 20.0],
                        Button::Preset(_) => [10.0, 20.0],
                        Button::Tool(Tool::Pencil) => [30.0, 10.0],
                        Button::Tool(Tool::Eraser) => [40.0, 10.0],
                        _ => [50.0, 10.0],
                    };
                    icon(cv, bx + 5.0, by + 5.0, uv);
                    if let (Button::Preset(d), true) = (b, over) {
                        tip = Some(if d < 0 { "previous_preset" } else { "next_preset" });
                    }
                }
            }
        }
        if let Some(k) = tip {
            g.tooltip(&[(g.tr(&format!("gui.refurbished_furniture.{k}")), WHITE)]);
        }
    }
}
