//! 画图的薄壳：轮盘、界面和提示框是照原来按 [`Gui`]（量字、翻译、图标）和 [`Canvas`]（色块、裁剪、变换）两个对象写的，
//! 这里把它们转到 [`GuiGraphics`] 上。

use modapi::Stack;
use modapi::client::GuiGraphics;
use modapi::client::edit_box::EditBox;
use modapi::client::key::KeyInput;
use modapi::client::screen::{ScreenCtx, Screens};
use std::cell::RefCell;

pub struct Pen<'a>(RefCell<&'a mut (dyn GuiGraphics + 'a)>);

impl<'a> Pen<'a> {
    pub fn new(g: &'a mut (dyn GuiGraphics + 'a)) -> Self {
        Self(RefCell::new(g))
    }
    /// 鼠标在 `mouse`；`shift` 是左右 Shift 按着没有。
    pub fn split(&self, mouse: (f32, f32), shift: bool) -> (Gui<'_, 'a>, Canvas<'_, 'a>) {
        let size = { let g = self.0.borrow(); (g.gui_width() as f32, g.gui_height() as f32) };
        (Gui { pen: self, size, mouse, shift }, Canvas { pen: self })
    }
}

pub struct Gui<'p, 'a> {
    pen: &'p Pen<'a>,
    pub size: (f32, f32),
    pub mouse: (f32, f32),
    pub shift: bool,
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
    pub fn item_name(&self, id: modapi::BlockId) -> String {
        self.pen.0.borrow_mut().item_name(&Stack::new(id, 1))
    }
    pub fn text(&self, cv: &mut Canvas, s: &str, x: f32, y: f32, color: u32, shadow: bool) {
        cv.at(x, y, |g, x, y| g.text(s, x, y, color, shadow));
    }
    pub fn item(&self, cv: &mut Canvas, stack: Stack, x: f32, y: f32) {
        cv.at(x, y, |g, x, y| g.item(&stack, x, y));
    }
    /// 行的颜色是 0xRRGGBB（照原模组的写法），引擎要带透明度，在这里补成不透明。
    pub fn tooltip(&self, lines: &[(String, u32)]) {
        let lines: Vec<_> = lines.iter().map(|(s, c)| (s.clone(), 0xFF00_0000 | c)).collect();
        self.pen.0.borrow_mut().tooltip(&lines, self.mouse.0 as i32, self.mouse.1 as i32);
    }
    /// 给要直接画的（输入框）。
    pub fn raw<R>(&self, f: impl FnOnce(&mut dyn GuiGraphics) -> R) -> R {
        f(&mut **self.pen.0.borrow_mut())
    }
}

pub struct Canvas<'p, 'a> {
    pen: &'p Pen<'a>,
}

/// [`Canvas::clip`] 开着的一层，交给 [`Canvas::unclip`]。
#[must_use]
pub struct Clip(());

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
    pub fn poly(&mut self, corners: [(f32, f32); 4], color: u32) {
        self.pen.0.borrow_mut().fill_quad(corners, color);
    }
    pub fn gradient(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, top: u32, bottom: u32) {
        self.pen.0.borrow_mut().fill_gradient(x0 as i32, y0 as i32, x1 as i32, y1 as i32, top, bottom);
    }
    pub fn clip(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) -> Clip {
        self.pen.0.borrow_mut().enable_scissor(x0 as i32, y0 as i32, x1 as i32, y1 as i32);
        Clip(())
    }
    pub fn unclip(&mut self, _: Clip) {
        self.pen.0.borrow_mut().disable_scissor();
    }
    /// 贴图 `assets/effortless/textures/<name>.png`，16×16。
    pub fn icon(&mut self, name: &str, x: f32, y: f32) {
        let path = format!("effortless:textures/{name}.png");
        self.at(x, y, |g, x, y| g.blit(&path, x, y, 0.0, 0.0, 16, 16, 16, 16, 0xFFFF_FFFF));
    }
    /// 原版精灵，四边 `border` 像素不拉伸。
    pub fn nine_slice(&mut self, sprite: &str, x: f32, y: f32, w: f32, h: f32, border: f32) {
        self.at(x, y, |g, x, y| g.blit_nine_sliced(sprite, x, y, w as i32, h as i32, border, 0xFFFF_FFFF));
    }
    /// 往后画的以 (x, y) 为中心放大 k 倍，[`pop`](Self::pop) 回来。
    pub fn push_scale(&mut self, x: f32, y: f32, k: f32) {
        let g = &mut **self.pen.0.borrow_mut();
        g.push_pose();
        g.pose_translate(x, y);
        g.pose_scale(k, k);
        g.pose_translate(-x, -y);
    }
    pub fn pop(&mut self) {
        self.pen.0.borrow_mut().pop_pose();
    }
    /// 往后画的都乘上它，返回原来的。
    pub fn set_alpha(&mut self, a: f32) -> f32 {
        self.pen.0.borrow_mut().set_alpha(a)
    }
}

/// 单行输入框，套在 [`EditBox`] 外面：按键在画之前才处理，手里没有 [`ScreenCtx`]。
pub struct Edit(EditBox);

impl Edit {
    pub fn new(text: &str, max: usize) -> Self {
        Self(EditBox::new(text, max))
    }
    pub fn text(&self) -> String {
        self.0.value()
    }
    pub fn focus(&mut self) {
        self.0.focus();
    }
    pub fn insert(&mut self, s: &str) {
        self.0.insert_text(s);
    }
    pub fn preedit(&mut self, s: &str) {
        self.0.preedit = s.into();
    }
    /// 返回要放进剪贴板的字；`paste` 是按下那时剪贴板里的。
    pub fn key(&mut self, k: &KeyInput, paste: Option<&str>) -> Option<String> {
        let screens = Screens::default();
        let mut cx = ScreenCtx { width: 0, height: 0, widgets: &mut Vec::new(), font_width: &mut |_| 0, screens: &screens, inventory_key: None, clipboard: &mut || paste.map(str::to_owned) };
        self.0.key_pressed(k, &mut cx);
        screens.take_clipboard()
    }
    /// 点在离框左边 `x` 的地方。
    pub fn click(&mut self, g: &Gui, x: f32) {
        self.0.click(&mut |s| g.text_width(s) as i32, x as f64);
    }
    pub fn draw(&mut self, g: &Gui, r: [f32; 4], focused: bool, hint: &str) {
        g.raw(|raw| self.0.render(raw, r.map(|v| v as i32), focused, hint));
    }
}

/// 左右 Shift 的键码。
pub fn is_shift(key: i32) -> bool {
    matches!(key, 225 | 229)
}

#[cfg(test)]
mod tests {
    use super::*;
    use modtest::client::{DrawKind, Recorded};

    /// 提示框的字不透明：少了透明度那一位，只剩一个空框。
    #[test]
    fn tooltip_text_is_opaque() {
        let mut rec = Recorded::new(320, 240);
        Pen::new(&mut rec).split((10.0, 20.0), false).0.tooltip(&[("标题".into(), 0xFF_FFFF), ("说明".into(), 0x55_5555)]);
        let got: Vec<_> = rec.calls.iter().filter(|d| d.kind == DrawKind::Tooltip).map(|d| (d.name.as_str(), d.color)).collect();
        assert_eq!(got, [("标题", 0xFFFF_FFFF), ("说明", 0xFF55_5555)]);
    }
}
