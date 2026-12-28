//! 电脑的界面（`ComputerScreen` + `TerminalWidget` + `ComputerSidebar` + `FixedWidthFontRenderer`），
//! 加上 cc_sable_control 的中文叠加（`TerminalWidgetMixin`：两格一个字，用平滑字体画在 12×9 的底色上）。

use computer::term::{Term, colour_of, decode_pair};
use computer::{Kind, Out};
use modapi::client::GuiGraphics;
use modapi::client::key::KeyInput;
use modapi::client::screen::{Screen, ScreenCtx};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::App;
use super::font::{self, Char};
use super::keys::{clipboard, glfw, to_terminal, typable};
use crate::input::CcInput;
use crate::net::Ask;

const FONT_W: i32 = 6;
const FONT_H: i32 = 9;
/// `TerminalWidget.MARGIN`、`ComputerBorderRenderer.BORDER`、`AbstractComputerMenu.SIDEBAR_WIDTH`。
const MARGIN: i32 = 2;
const BORDER: i32 = 12;
const SIDEBAR_W: i32 = 17;
/// `ComputerSidebar.HEIGHT` = (12 + 2·2)·2 + 3·2。
const SIDEBAR_H: i32 = 38;
const BUTTON: i32 = 12;
const TERMINATE_TIME: f32 = 0.5;
const KEY_SUPPRESS_DELAY: f32 = 0.2;
/// `Colour` 的次序：BLACK = 0，WHITE = 15。
const BLACK: u8 = 0;
const WHITE: u8 = 15;
const PLAIN: u32 = 0xFFFF_FFFF;
const GRAY: u32 = 0xFFAA_AAAA;
/// 键码：Esc、V、T、S、R、左右 Ctrl。
const ESCAPE: i32 = 41;
const V: i32 = 25;
const TIMED: [i32; 3] = [23, 22, 21];
const CTRL: [i32; 2] = [224, 228];

type Point = (i32, i32);

pub struct TermScreen {
    app: App,
    id: u32,
    kind: Kind,
    keys: HashSet<i32>,
    /// 按着 Ctrl：系统还会给字，不要。
    ctrl: bool,
    last: Point,
    /// 在屏幕上按着哪个鼠标键。
    down: Option<u8>,
    /// 按住 Ctrl+T、S、R 多久了（-1 = 没按）。
    timers: [f32; 3],
    ticks: u64,
    /// 界面多大，`init` 时记下。
    size: Point,
    glyphs: HashMap<(char, u32), Char>,
}

impl TermScreen {
    pub fn new(app: App, id: u32, pocket: bool) -> Self {
        let kind = if pocket { Kind::Pocket } else { Kind::Computer };
        Self { app, id, kind, keys: HashSet::new(), ctrl: false, last: (1, 1), down: None, timers: [-1.0; 3], ticks: 0, size: (0, 0), glyphs: HashMap::new() }
    }

    fn send(&self, input: CcInput) {
        self.app.ask(Ask::Input { id: self.id, input });
    }

    /// 现在的屏幕；还没发来是 None。
    pub fn out(&self) -> Option<Arc<Out>> {
        self.app.screen(self.id)
    }

    fn cells(&self) -> Point {
        let (w, h) = self.out().map_or(self.kind.size(), |o| (o.term.w, o.term.h));
        (w as i32, h as i32)
    }

    /// 界面左上角、第一个字的左上角。
    fn layout(&self) -> (Point, Point) {
        let (w, h) = self.cells();
        let (iw, ih) = (w * FONT_W + (MARGIN + BORDER) * 2 + SIDEBAR_W, h * FONT_H + (MARGIN + BORDER) * 2);
        let (left, top) = ((self.size.0 - iw).div_euclid(2), (self.size.1 - ih).div_euclid(2));
        ((left, top), (left + SIDEBAR_W + BORDER + MARGIN, top + BORDER + MARGIN))
    }

    /// 侧栏的两个按钮：开关、终止。
    fn buttons(&self) -> [Point; 2] {
        let ((l, t), _) = self.layout();
        let (x, y) = (l + 4, t + BORDER + 5);
        [(x, y), (x, y + BUTTON + 4)]
    }

    fn over(&self, x: f64, y: f64) -> Option<usize> {
        self.buttons().iter().position(|&(bx, by)| x >= bx as f64 && y >= by as f64 && x < (bx + BUTTON) as f64 && y < (by + BUTTON) as f64)
    }

    /// 鼠标在第几个字上，从 1 数。
    fn cell(&self, x: f64, y: f64) -> Option<Point> {
        let (_, (ix, iy)) = self.layout();
        let (w, h) = self.cells();
        let (cx, cy) = (((x - ix as f64) / FONT_W as f64).floor() as i32 + 1, ((y - iy as f64) / FONT_H as f64).floor() as i32 + 1);
        ((1..=w).contains(&cx) && (1..=h).contains(&cy)).then_some((cx, cy))
    }

    fn typed(&self, ch: char) {
        let c = to_terminal(ch as u32);
        if typable(c) && c >= 32 {
            self.send(CcInput::Char(c as u8));
        }
    }
}

/// 界面给的鼠标键（1 左、2 中、3 右）→ 电脑的（1 左、2 右、3 中）。
fn button(b: i32) -> Option<u8> {
    [1, 3, 2].get(usize::try_from(b - 1).ok()?).copied()
}

impl Screen for TermScreen {
    fn id(&self) -> &str {
        "cc_system_devices:computer"
    }

    fn init(&mut self, cx: &mut ScreenCtx) {
        self.size = (cx.width, cx.height);
    }

    fn is_pause_screen(&self) -> bool {
        false
    }

    /// 每刻走一下 Ctrl+T、S、R 的计时（`TerminalWidget.update`）。
    fn tick(&mut self) {
        self.ticks += 1;
        for (i, act) in [CcInput::Terminate, CcInput::Shutdown, CcInput::Reboot].into_iter().enumerate() {
            let t = &mut self.timers[i];
            if (0.0..TERMINATE_TIME).contains(t) {
                *t += 0.05;
                if *t > TERMINATE_TIME {
                    self.send(act);
                }
            }
        }
    }

    fn key_pressed(&mut self, k: &KeyInput, cx: &mut ScreenCtx) -> bool {
        self.ctrl = k.mods.ctrl;
        if k.key == ESCAPE {
            return false;
        }
        // Screen.isPaste
        if k.key == V && k.mods.ctrl && !k.mods.shift {
            let text = (cx.clipboard)().map(|s| clipboard(&s)).unwrap_or_default();
            if !text.is_empty() {
                self.send(CcInput::Paste(text));
            }
            return true;
        }
        if k.mods.ctrl
            && let Some(i) = TIMED.iter().position(|t| *t == k.key)
            && self.timers[i] < 0.0
        {
            self.timers[i] = 0.0;
        }
        if let Some(g) = glfw(k.key)
            && self.timers.iter().all(|&t| t < KEY_SUPPRESS_DELAY)
        {
            let repeat = !self.keys.insert(g);
            self.send(CcInput::Key(g, repeat));
        }
        // 都给电脑，物品栏键、快捷栏键也是
        true
    }

    fn key_released(&mut self, k: &KeyInput) -> bool {
        if let Some(g) = glfw(k.key) {
            self.keys.remove(&g);
            self.send(CcInput::KeyUp(g));
        }
        if let Some(i) = TIMED.iter().position(|t| *t == k.key) {
            self.timers[i] = -1.0;
        }
        if CTRL.contains(&k.key) {
            self.timers = [-1.0; 3];
            self.ctrl = false;
        }
        true
    }

    fn char_typed(&mut self, ch: char) -> bool {
        // Ctrl 组合键 GLFW 不给字
        if !self.ctrl {
            self.typed(ch);
        }
        true
    }

    fn mouse_clicked(&mut self, x: f64, y: f64, b: i32) -> bool {
        if b == 1
            && let Some(i) = self.over(x, y)
        {
            self.app.screens().play_down_sound();
            let on = self.out().is_some_and(|o| o.on);
            self.send(match (i, on) {
                (0, true) => CcInput::Shutdown,
                (0, false) => CcInput::TurnOn,
                _ => CcInput::Terminate,
            });
            return true;
        }
        if let (Some((x, y)), Some(button)) = (self.cell(x, y), button(b)) {
            (self.last, self.down) = ((x, y), Some(button));
            self.send(CcInput::Click { button, x, y });
            return true;
        }
        false
    }

    fn mouse_released(&mut self, x: f64, y: f64, b: i32) -> bool {
        let Some((x, y)) = self.cell(x, y) else { return false };
        self.last = (x, y);
        if let Some(button) = self.down.filter(|d| button(b) == Some(*d)) {
            self.down = None;
            self.send(CcInput::Up { button, x, y });
        }
        true
    }

    fn mouse_dragged(&mut self, x: f64, y: f64, _: i32, _: f64, _: f64) -> bool {
        if let (Some(button), Some((x, y))) = (self.down, self.cell(x, y))
            && (x, y) != self.last
        {
            self.last = (x, y);
            self.send(CcInput::Drag { button, x, y });
        }
        self.down.is_some()
    }

    fn mouse_scrolled(&mut self, x: f64, y: f64, d: f64) -> bool {
        let Some((x, y)) = self.cell(x, y).filter(|_| d != 0.0) else { return false };
        self.last = (x, y);
        self.send(CcInput::Scroll { down: d < 0.0, x, y });
        true
    }

    /// `UserComputerInput.releaseInputs`：还按着的都松开。
    fn removed(&mut self) {
        for k in std::mem::take(&mut self.keys) {
            self.send(CcInput::KeyUp(k));
        }
        if let Some(button) = self.down.take() {
            self.send(CcInput::Up { button, x: self.last.0, y: self.last.1 });
        }
        self.app.closed(self.id);
    }

    fn render(&mut self, g: &mut dyn GuiGraphics, mx: i32, my: i32, _: f32) {
        self.size = (g.gui_width(), g.gui_height());
        let ((left, top), (ix, iy)) = self.layout();
        let (w, h) = self.cells();
        let (tw, th) = (w * FONT_W + MARGIN * 2, h * FONT_H + MARGIN * 2);
        // renderBg：边框、侧栏
        nine(g, "computercraft:textures/gui/border_advanced.png", [ix - MARGIN - BORDER, iy - MARGIN - BORDER, tw + BORDER * 2, th + BORDER * 2], (36, 36), [12; 4]);
        nine(g, "computercraft:textures/gui/sidebar_advanced.png", [left, top + BORDER, SIDEBAR_W, SIDEBAR_H], (17, 14), [3, 4, 0, 3]);
        let out = self.out();
        match &out {
            Some(o) => {
                terminal(g, &o.term, ix, iy, self.ticks);
                self.unicode(g, o, ix, iy);
            }
            // drawEmptyTerminal
            None => g.fill(ix - MARGIN, iy - MARGIN, ix - MARGIN + tw, iy - MARGIN + th, 0xFF11_1111),
        }
        // 侧栏的按钮，指着的换一张图
        let on = out.is_some_and(|o| o.on);
        let hover = self.over(mx as f64, my as f64);
        for (i, (x, y)) in self.buttons().into_iter().enumerate() {
            let name = match i {
                0 if on => "turned_on",
                0 => "turned_off",
                _ => "terminate",
            };
            let lit = if hover == Some(i) { "_hover" } else { "" };
            g.blit(&format!("computercraft:textures/gui/sprites/buttons/{name}{lit}.png"), x, y, 0.0, 0.0, BUTTON, BUTTON, BUTTON, BUTTON, PLAIN);
        }
        let tip: &[(&str, u32)] = match hover {
            Some(0) if on => &[("turn_off", PLAIN), ("turn_off.key", GRAY)],
            Some(0) => &[("turn_on", PLAIN)],
            Some(_) => &[("terminate", PLAIN), ("terminate.key", GRAY)],
            None => return,
        };
        let lines: Vec<_> = tip.iter().map(|(k, c)| (g.translate(&format!("gui.computercraft.tooltip.{k}"), &[]), *c)).collect();
        g.tooltip(&lines, mx, my);
    }
}

/// 九宫格，中间的平铺。`border` 是左、上、右、下。
fn nine(g: &mut dyn GuiGraphics, tex: &str, [x, y, w, h]: [i32; 4], (tw, th): Point, [l, t, r, b]: [i32; 4]) {
    /// 一个方向上的几段：画在哪、多长、取贴图的哪。
    fn parts(len: i32, tex: i32, a: i32, b: i32) -> Vec<[i32; 3]> {
        let mid = tex - a - b;
        let mut v = vec![[0, a, 0]];
        let mut at = a;
        while at < len - b {
            let n = mid.min(len - b - at);
            v.push([at, n, a]);
            at += n;
        }
        v.push([len - b, b, tex - b]);
        v.retain(|p| p[1] > 0);
        v
    }
    let columns = parts(w, tw, l, r);
    for [dy, ph, v] in parts(h, th, t, b) {
        for &[dx, pw, u] in &columns {
            g.blit(tex, x + dx, y + dy, u as f32, v as f32, pw, ph, tw, th, PLAIN);
        }
    }
}

fn argb(term: &Term, i: u8) -> u32 {
    0xFF00_0000 | term.render_colour(i)
}

/// `FixedWidthFontRenderer.drawTerminal`：底色（带四边的边距）、字、光标。`ticks` 给光标闪（每 8 刻换一次）。
fn terminal(g: &mut dyn GuiGraphics, term: &Term, x: i32, y: i32, ticks: u64) {
    let (w, h) = (term.w, term.h);
    let bg = |i: usize| argb(term, 15 - colour_of(term.bgs[i], BLACK));
    for r in 0..h {
        // 头一行、末一行往外多画一条边
        let y0 = y + r as i32 * FONT_H - if r == 0 { MARGIN } else { 0 };
        let y1 = y + (r as i32 + 1) * FONT_H + if r + 1 == h { MARGIN } else { 0 };
        let base = r * w;
        let mut start = 0;
        for i in 1..=w {
            if i == w || term.bgs[base + i] != term.bgs[base + start] {
                let x0 = x + start as i32 * FONT_W - if start == 0 { MARGIN } else { 0 };
                let x1 = x + i as i32 * FONT_W + if i == w { MARGIN } else { 0 };
                g.fill(x0, y0, x1, y1, bg(base + start));
                start = i;
            }
        }
    }
    let mut ch = |cx: i32, cy: i32, c: u8, colour: u32| {
        if c != 0 && c != b' ' {
            let (u, v) = (1 + (c % 16) as i32 * 8, 1 + (c / 16) as i32 * 11);
            g.blit("computercraft:textures/gui/term_font.png", x + cx * FONT_W, y + cy * FONT_H, u as f32, v as f32, FONT_W, FONT_H, 256, 256, colour);
        }
    };
    for r in 0..h {
        for c in 0..w {
            let i = r * w + c;
            ch(c as i32, r as i32, term.text[i], argb(term, 15 - colour_of(term.fgs[i], BLACK)));
        }
    }
    // drawCursor：FrameInfo.getGlobalCursorBlink
    if term.cursor_visible() && (ticks / 8) % 2 == 0 {
        ch(term.cx, term.cy, b'_', argb(term, 15 - term.fg));
    }
}

impl TermScreen {
    /// `TerminalWidgetMixin.renderUnicode`：两格一个汉字（或 `unicode.encode` 登记的动态字加空格），画 12×9 的底色再居中画字。
    fn unicode(&mut self, g: &mut dyn GuiGraphics, o: &Out, x: i32, y: i32) {
        let term = &o.term;
        let (w, h) = (term.w, term.h);
        let scale = g.gui_scale();
        for r in 0..h {
            let mut c = 0;
            while c < w {
                let i = r * w + c;
                let next = (c + 1 < w).then(|| term.text[i + 1]);
                let (text, two) = match next.and_then(|n| decode_pair(term.text[i], n)) {
                    Some(ch) => (ch.to_string(), true),
                    None => match o.glyphs.iter().find(|q| q.0 == term.text[i]) {
                        Some((_, t)) => (t.clone(), next == Some(b' ')),
                        None => (String::new(), false),
                    },
                };
                if !text.is_empty() {
                    let fg = argb(term, 15 - colour_of(term.fgs[i], WHITE));
                    let (cx, cy) = (x + c as i32 * FONT_W, y + r as i32 * FONT_H);
                    g.fill(cx, cy, cx + 12, cy + 9, argb(term, 15 - colour_of(term.bgs[i], BLACK)));
                    let known = &mut self.glyphs;
                    for ch in text.chars() {
                        known.entry((ch, scale.to_bits())).or_insert_with(|| font::char(ch, scale));
                    }
                    let list: Vec<&Char> = text.chars().map(|ch| &known[&(ch, scale.to_bits())]).collect();
                    // Font.width：前进宽度加起来取整
                    let width = list.iter().map(|q| q.advance).sum::<f32>().ceil();
                    let mut pen = cx as f32 + ((12.0 - width) / 2.0).trunc();
                    for q in list {
                        if q.w > 0 {
                            g.push_pose();
                            // 基线在这行往下 7（默认字体的 ascent）
                            g.pose_translate(pen + q.left / scale, cy as f32 + 7.0 + q.top / scale);
                            g.pose_scale(1.0 / scale, 1.0 / scale);
                            g.blit(&q.texture, 0, 0, 0.0, 0.0, q.w, q.h, q.w, q.h, fg);
                            g.pop_pose();
                        }
                        pen += q.advance;
                    }
                    if two {
                        c += 1;
                    }
                }
                c += 1;
            }
        }
    }
}
