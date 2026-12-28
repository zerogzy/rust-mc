//! 画图的薄壳：界面是照原来按 [`Gui`]（量字、翻译、图标）和 [`Canvas`]（色块、贴图）两个对象写的，这里把它们转到 [`GuiGraphics`] 上。

use modapi::client::GuiGraphics;
use modapi::client::edit_box::EditBox;
use modapi::client::key::KeyInput;
use modapi::client::screen::{ScreenCtx, Screens};
use modapi::{BlockId, Stack};
use std::cell::RefCell;

/// 界面上发生的一件事。
pub enum In {
    /// 鼠标动了（每帧也来一次）。
    Move,
    /// 左键。
    Down,
    Up,
    Wheel(f32),
    /// 按键，按下那时剪贴板里的字（只有 Ctrl+V 时有）。
    Key(KeyInput, Option<String>),
    Release(KeyInput),
    Text(String),
    Preedit(String),
}

/// 界面处理完要外面做的。
pub enum Out {
    Click,
    Sound(&'static str),
    Copy(String),
    Ask(crate::net::Ask),
    Close,
}

pub struct Pen<'a>(RefCell<&'a mut (dyn GuiGraphics + 'a)>);

impl<'a> Pen<'a> {
    pub fn new(g: &'a mut (dyn GuiGraphics + 'a)) -> Self {
        Self(RefCell::new(g))
    }
    /// 鼠标在 `mouse`；`shift`、`ctrl` 是按着没有。
    pub fn split(&self, mouse: (f32, f32), shift: bool, ctrl: bool) -> (Gui<'_, 'a>, Canvas<'_, 'a>) {
        let size = { let g = self.0.borrow(); (g.gui_width() as f32, g.gui_height() as f32) };
        (Gui { pen: self, size, mouse, shift, ctrl }, Canvas { pen: self })
    }
}

pub struct Gui<'p, 'a> {
    pen: &'p Pen<'a>,
    pub size: (f32, f32),
    pub mouse: (f32, f32),
    pub shift: bool,
    pub ctrl: bool,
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
    /// 这种东西本来的名字。
    pub fn item_name(&self, id: BlockId) -> String {
        self.pen.0.borrow_mut().item_name(&Stack::new(id, 1))
    }
    /// 这一叠显示的名字，改过名的是改的那个。
    pub fn stack_name(&self, s: &Stack) -> String {
        let l = self.lines(s).into_iter().next().map_or(String::new(), |l| l.0);
        l.strip_prefix("§o").map(str::to_owned).unwrap_or(l)
    }
    /// 提示框里的几行。
    pub fn lines(&self, s: &Stack) -> Vec<(String, u32)> {
        self.pen.0.borrow_mut().tooltip_lines(s)
    }
    pub fn text(&self, cv: &mut Canvas, s: &str, x: f32, y: f32, color: u32, shadow: bool) {
        cv.at(x, y, |g, x, y| g.text(s, x, y, color, shadow));
    }
    pub fn item(&self, cv: &mut Canvas, stack: Stack, x: f32, y: f32) {
        cv.at(x, y, |g, x, y| g.item(&stack, x, y));
    }
    pub fn tooltip(&self, lines: &[(String, u32)]) {
        if !lines.is_empty() {
            self.pen.0.borrow_mut().tooltip(lines, self.mouse.0 as i32, self.mouse.1 as i32);
        }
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
    /// 给要直接画的（输入框、立体预览）。
    pub fn raw<R>(&self, f: impl FnOnce(&mut dyn GuiGraphics) -> R) -> R {
        f(&mut **self.pen.0.borrow_mut())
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
    pub fn gradient(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, top: u32, bottom: u32) {
        self.pen.0.borrow_mut().fill_gradient(x0 as i32, y0 as i32, x1 as i32, y1 as i32, top, bottom);
    }
    /// 贴图里从 (u, v) 起 w×h 的一块，原大小画在 (x, y)。
    #[allow(clippy::too_many_arguments)]
    pub fn blit(&mut self, t: Tex, x: f32, y: f32, w: f32, h: f32, u: f32, v: f32, color: u32) {
        self.at(x, y, |g, x, y| g.blit(t.0, x, y, u, v, w as i32, h as i32, t.1, t.2, color));
    }
    /// 整张贴图拉到 w×h。
    pub fn stretch(&mut self, t: Tex, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4]) {
        self.at(x, y, |g, x, y| {
            g.push_pose();
            g.pose_translate(x as f32, y as f32);
            g.pose_scale(w / uv[2], h / uv[3]);
            g.blit(t.0, 0, 0, uv[0], uv[1], uv[2] as i32, uv[3] as i32, t.1, t.2, 0xFFFF_FFFF);
            g.pop_pose();
        });
    }
    /// 引擎认得的界面图（`ns:路径`，在 `textures/gui/sprites/` 下）。
    pub fn sprite(&mut self, name: &str, [x, y, w, h]: [f32; 4]) {
        self.at(x, y, |g, x, y| g.blit_sprite(name, x, y, w as i32, h as i32, 0xFFFF_FFFF));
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
    /// 以 (x, y) 为左上角，`f` 里画的整个乘 `k`；`f` 里的坐标从 0 起。
    pub fn scaled_at(&mut self, x: f32, y: f32, k: f32, f: impl FnOnce(&mut Self)) {
        {
            let g = &mut **self.pen.0.borrow_mut();
            g.push_pose();
            g.pose_translate(x, y);
            g.pose_scale(k, k);
        }
        f(self);
        self.pen.0.borrow_mut().pop_pose();
    }
    /// `f` 里画的整个乘 `k`（以左上角为准）。
    pub fn scaled(&mut self, k: f32, f: impl FnOnce(&mut Self)) {
        {
            let g = &mut **self.pen.0.borrow_mut();
            g.push_pose();
            g.pose_scale(k, k);
        }
        f(self);
        self.pen.0.borrow_mut().pop_pose();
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
    pub fn color(&mut self, c: u32) {
        self.0.color = c;
    }
    pub fn focus(&mut self) {
        self.0.focus();
    }
    pub fn insert(&mut self, s: &str) {
        self.0.insert_text(s);
    }
    pub fn preedit(&mut self, s: String) {
        self.0.preedit = s;
    }
    /// 返回要放进剪贴板的字；`paste` 是按下那时剪贴板里的。
    pub fn key(&mut self, k: &KeyInput, paste: Option<&str>) -> Option<String> {
        let screens = Screens::default();
        let mut cx =
            ScreenCtx { width: 0, height: 0, widgets: &mut Vec::new(), font_width: &mut |_| 0, screens: &screens, inventory_key: None, clipboard: &mut || paste.map(str::to_owned) };
        self.0.key_pressed(k, &mut cx);
        screens.take_clipboard()
    }
    /// 点在离框左边 `x` 的地方。
    pub fn click(&mut self, g: &Gui, x: f32) {
        self.0.click(&mut |s| g.text_width(s) as i32, x as f64);
    }
    /// 连底框一起画。
    pub fn draw(&mut self, g: &Gui, r: [f32; 4]) {
        g.raw(|raw| self.0.render(raw, r.map(|v| v as i32), true, ""));
    }
    /// 不画底框，只画里面的字（字离左边 4 像素）。
    pub fn draw_bare(&mut self, g: &Gui, r: [f32; 4], focused: bool, hint: &str) {
        g.raw(|raw| self.0.render_bare(raw, r.map(|v| v as i32), focused, hint));
    }
}
