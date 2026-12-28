//! 画图的薄壳：界面是照原来按 [`Gui`]（量字、翻译、图标）和 [`Canvas`]（色块、贴图）两个对象写的，这里把它们转到 [`GuiGraphics`] 上。

use modapi::client::GuiGraphics;
use modapi::client::key::KeyInput;
use modapi::Stack;
use std::cell::RefCell;

/// 界面上发生的一件事。
pub enum In {
    /// 左键，按着 Shift 没有。
    Down(bool),
    Wheel(f32),
    /// 按键，按下那时剪贴板里的字（只有 Ctrl+V 时有）。
    Key(KeyInput, Option<String>),
    Text(String),
    Preedit(String),
}

/// 界面处理完要外面做的。
pub enum Out {
    Click,
    Copy(String),
    Ask(crate::net::Ask),
    Close,
}

pub struct Pen<'a>(RefCell<&'a mut (dyn GuiGraphics + 'a)>);

impl<'a> Pen<'a> {
    pub fn new(g: &'a mut (dyn GuiGraphics + 'a)) -> Self {
        Self(RefCell::new(g))
    }
    /// 鼠标在 `mouse`。
    pub fn split(&self, mouse: (f32, f32)) -> (Gui<'_, 'a>, Canvas<'_, 'a>) {
        let size = { let g = self.0.borrow(); (g.gui_width() as f32, g.gui_height() as f32) };
        (Gui { pen: self, size, mouse }, Canvas { pen: self })
    }
}

pub struct Gui<'p, 'a> {
    pen: &'p Pen<'a>,
    pub size: (f32, f32),
    pub mouse: (f32, f32),
}

impl Gui<'_, '_> {
    pub fn tr(&self, key: &str) -> String {
        self.fill(key, &[])
    }
    pub fn fill(&self, key: &str, args: &[&str]) -> String {
        self.pen.0.borrow_mut().translate(key, args)
    }
    pub fn wrap(&self, s: &str, width: f32) -> Vec<String> {
        self.pen.0.borrow_mut().split(s, width as i32)
    }
    pub fn text_width(&self, s: &str) -> f32 {
        self.pen.0.borrow_mut().text_width(s) as f32
    }
    pub fn text(&self, cv: &mut Canvas, s: &str, x: f32, y: f32, color: u32, shadow: bool) {
        cv.at(x, y, |g, x, y| g.text(s, x, y, color, shadow));
    }
    pub fn item(&self, cv: &mut Canvas, stack: Stack, x: f32, y: f32) {
        cv.at(x, y, |g, x, y| g.item(&stack, x, y));
    }
    /// 按钮，字居中；不能按的是灰的。
    pub fn button(&self, cv: &mut Canvas, label: &str, r: [f32; 4], enabled: bool) {
        let [x, y, w, h] = r;
        let over = enabled && super::inside(r, [self.mouse.0, self.mouse.1]);
        cv.nine_slice(if !enabled { "minecraft:widget/button_disabled" } else if over { "minecraft:widget/button_highlighted" } else { "minecraft:widget/button" }, r, 3.0);
        if !label.is_empty() {
            let tw = self.text_width(label);
            self.text(cv, label, x + ((w - tw) / 2.0).floor(), y + ((h - 8.0) / 2.0).floor(), if enabled { 0xFFFF_FFFF } else { 0xFFA0_A0A0 }, true);
        }
    }
}

/// 一张贴图：完整 id 和多大。
#[derive(Clone, Copy)]
pub struct Tex(pub &'static str, pub i32, pub i32);

pub struct Canvas<'p, 'a> {
    pen: &'p Pen<'a>,
}

impl Canvas<'_, '_> {
    /// 坐标不是整数时先把画笔挪过去。
    fn at(&mut self, x: f32, y: f32, f: impl FnOnce(&mut dyn GuiGraphics, i32, i32)) {
        let g = &mut **self.pen.0.borrow_mut();
        let (fx, fy) = (x.fract(), y.fract());
        if fx == 0.0 && fy == 0.0 {
            return f(g, x as i32, y as i32);
        }
        g.push_pose();
        g.pose_translate(fx, fy);
        f(g, x.trunc() as i32, y.trunc() as i32);
        g.pop_pose();
    }
    pub fn fill(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: u32) {
        let g = &mut **self.pen.0.borrow_mut();
        if [x0, y0, x1, y1].iter().all(|v| v.fract() == 0.0) {
            g.fill(x0 as i32, y0 as i32, x1 as i32, y1 as i32, color);
        } else {
            g.fill_quad([(x0, y0), (x1, y0), (x1, y1), (x0, y1)], color);
        }
    }
    /// 贴图里从 (u, v) 起 w×h 的一块，原大小画在 (x, y)。
    #[allow(clippy::too_many_arguments)]
    pub fn blit(&mut self, t: Tex, x: f32, y: f32, w: f32, h: f32, u: f32, v: f32, color: u32) {
        self.at(x, y, |g, x, y| g.blit(t.0, x, y, u, v, w as i32, h as i32, t.1, t.2, color));
    }
    /// 四边留 `border` 像素不拉伸。
    pub fn nine_slice(&mut self, name: &str, [x, y, w, h]: [f32; 4], border: f32) {
        self.at(x, y, |g, x, y| g.blit_nine_sliced(name, x, y, w as i32, h as i32, border, 0xFFFF_FFFF));
    }
    /// 只在框里画，直到 [`unclip`](Self::unclip)。
    pub fn clip(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.pen.0.borrow_mut().enable_scissor(x0 as i32, y0 as i32, x1 as i32, y1 as i32);
    }
    pub fn unclip(&mut self) {
        self.pen.0.borrow_mut().disable_scissor();
    }
}
