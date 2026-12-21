//! CC 电脑的界面（ComputerScreen + TerminalWidget + ComputerSidebar + FixedWidthFontRenderer），
//! 加上 cc_sable_control 的中文叠加（TerminalWidgetMixin：两格一个字，用平滑字体画在 12×9 的底色上）。

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use glam::IVec3;
use winit::keyboard::KeyCode;

use crate::gui::Gui;
use crate::gui::atlas::Rect;
use crate::gui::canvas::Canvas;
use crate::gui::screen::tooltip;
use crate::guns::ui::{In, Out};
use computer::term::{Term, colour_of, decode_pair};
use computer::{Host, Val};

const FONT_W: f32 = 6.0;
const FONT_H: f32 = 9.0;
/// TerminalWidget 的 MARGIN、ComputerBorderRenderer.BORDER、AbstractComputerMenu.SIDEBAR_WIDTH。
const MARGIN: f32 = 2.0;
const BORDER: f32 = 12.0;
const SIDEBAR_W: f32 = 17.0;
/// ComputerSidebar.HEIGHT = (12 + 2·2)·2 + 3·2。
const SIDEBAR_H: f32 = 38.0;
const TERMINATE_TIME: f32 = 0.5;
const KEY_SUPPRESS_DELAY: f32 = 0.2;
/// Colour 枚举顺序：BLACK = 0，WHITE = 15。
const BLACK: u8 = 0;
const WHITE: u8 = 15;

/// 平滑字体（cc_system_devices:smooth_zh，ttf 9 号）画好的一个字。
#[derive(Clone, Copy)]
pub struct Glyph {
    rect: Rect,
    /// 屏幕像素：左边距、基线上方多高、宽、高；前进宽度（GUI 像素）。
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    advance: f32,
}

pub(crate) fn font() -> &'static ab_glyph::FontRef<'static> {
    static F: OnceLock<ab_glyph::FontRef<'static>> = OnceLock::new();
    F.get_or_init(|| ab_glyph::FontRef::try_from_slice(include_bytes!("../../data/cc/cc_system_smooth_cjk.ttf")).expect("cc 平滑字体坏了"))
}

/// 按屏幕像素画（GUI 缩放 × 9 号），画一次放进图集。
fn glyph(g: &mut Gui, c: char, scale: f32) -> Option<Glyph> {
    use ab_glyph::{Font, ScaleFont};
    let key = (c, scale.to_bits());
    if let Some(x) = g.cc_glyphs.get(&key) {
        return *x;
    }
    let f = font();
    let px = ab_glyph::PxScale::from(9.0 * scale);
    let sf = f.as_scaled(px);
    let id = f.glyph_id(c);
    let advance = sf.h_advance(id) / scale;
    let r = f.outline_glyph(id.with_scale(px)).map(|o| {
        let b = o.px_bounds();
        let (w, h) = (b.width().ceil() as u32, b.height().ceil() as u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        o.draw(|x, y, a| {
            if x < w && y < h {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[255, 255, 255, (a.clamp(0.0, 1.0) * 255.0) as u8]);
            }
        });
        let rect = g.atlas.add_raw(w.max(1), h.max(1), rgba);
        Glyph { rect, left: b.min.x, top: b.min.y, w: w as f32, h: h as f32, advance }
    });
    let r = r.or(Some(Glyph { rect: Rect::default(), left: 0.0, top: 0.0, w: 0.0, h: 0.0, advance }));
    g.cc_glyphs.insert(key, r);
    r
}

/// GLFW 的键码（KeyEventServerMessage 送的就是它，Lua 的 keys 表按它）。
pub fn glfw(k: KeyCode) -> Option<i32> {
    use KeyCode::*;
    Some(match k {
        Space => 32,
        Quote => 39,
        Comma => 44,
        Minus => 45,
        Period => 46,
        Slash => 47,
        Digit0 => 48,
        Digit1 => 49,
        Digit2 => 50,
        Digit3 => 51,
        Digit4 => 52,
        Digit5 => 53,
        Digit6 => 54,
        Digit7 => 55,
        Digit8 => 56,
        Digit9 => 57,
        Semicolon => 59,
        Equal => 61,
        KeyA => 65,
        KeyB => 66,
        KeyC => 67,
        KeyD => 68,
        KeyE => 69,
        KeyF => 70,
        KeyG => 71,
        KeyH => 72,
        KeyI => 73,
        KeyJ => 74,
        KeyK => 75,
        KeyL => 76,
        KeyM => 77,
        KeyN => 78,
        KeyO => 79,
        KeyP => 80,
        KeyQ => 81,
        KeyR => 82,
        KeyS => 83,
        KeyT => 84,
        KeyU => 85,
        KeyV => 86,
        KeyW => 87,
        KeyX => 88,
        KeyY => 89,
        KeyZ => 90,
        BracketLeft => 91,
        Backslash => 92,
        BracketRight => 93,
        Backquote => 96,
        Escape => 256,
        Enter => 257,
        Tab => 258,
        Backspace => 259,
        Insert => 260,
        Delete => 261,
        ArrowRight => 262,
        ArrowLeft => 263,
        ArrowDown => 264,
        ArrowUp => 265,
        PageUp => 266,
        PageDown => 267,
        Home => 268,
        End => 269,
        CapsLock => 280,
        ScrollLock => 281,
        NumLock => 282,
        PrintScreen => 283,
        Pause => 284,
        F1 => 290,
        F2 => 291,
        F3 => 292,
        F4 => 293,
        F5 => 294,
        F6 => 295,
        F7 => 296,
        F8 => 297,
        F9 => 298,
        F10 => 299,
        F11 => 300,
        F12 => 301,
        F13 => 302,
        F14 => 303,
        F15 => 304,
        F16 => 305,
        F17 => 306,
        F18 => 307,
        F19 => 308,
        F20 => 309,
        F21 => 310,
        F22 => 311,
        F23 => 312,
        F24 => 313,
        F25 => 314,
        Numpad0 => 320,
        Numpad1 => 321,
        Numpad2 => 322,
        Numpad3 => 323,
        Numpad4 => 324,
        Numpad5 => 325,
        Numpad6 => 326,
        Numpad7 => 327,
        Numpad8 => 328,
        Numpad9 => 329,
        NumpadDecimal => 330,
        NumpadDivide => 331,
        NumpadMultiply => 332,
        NumpadSubtract => 333,
        NumpadAdd => 334,
        NumpadEnter => 335,
        NumpadEqual => 336,
        ShiftLeft => 340,
        ControlLeft => 341,
        AltLeft => 342,
        SuperLeft => 343,
        ShiftRight => 344,
        ControlRight => 345,
        AltRight => 346,
        SuperRight => 347,
        ContextMenu => 348,
        _ => return None,
    })
}

/// StringUtil.unicodeToTerminal（-1 = 换不了）。
fn to_terminal(c: u32) -> i32 {
    let c = c as i32;
    if c == 0 || c == 9 || c == 10 || c == 13 || (32..=126).contains(&c) || (160..=255).contains(&c) {
        return c;
    }
    if (0x1FB00..=0x1FB13).contains(&c) {
        return c + (129 - 0x1fb00);
    }
    if (0x1FB14..=0x1FB1D).contains(&c) {
        return c + (150 - 0x1fb14);
    }
    match c {
        0x263A => 1,
        0x263B => 2,
        0x2665 => 3,
        0x2666 => 4,
        0x2663 => 5,
        0x2660 => 6,
        0x2022 => 7,
        0x25D8 => 8,
        0x2642 => 11,
        0x2640 => 12,
        0x266A => 14,
        0x266B => 15,
        0x25BA => 16,
        0x25C4 => 17,
        0x2195 => 18,
        0x203C => 19,
        0x25AC => 22,
        0x21A8 => 23,
        0x2191 => 24,
        0x2193 => 25,
        0x2192 => 26,
        0x2190 => 27,
        0x221F => 28,
        0x2194 => 29,
        0x25B2 => 30,
        0x25BC => 31,
        0x1FB99 => 127,
        0x258C => 149,
        _ => -1,
    }
}

fn typable(c: i32) -> bool {
    (1..=255).contains(&c) && c != 13 && c != 10
}

/// StringUtil.getClipboardString：最多 512 个，换不了的丢掉，碰到打不出的停。
fn clipboard(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for ch in s.chars().take(512) {
        let c = to_terminal(ch as u32);
        if c < 0 {
            continue;
        }
        if !typable(c) {
            break;
        }
        out.push(c as u8);
    }
    out
}

/// 身上的口袋电脑现在的样子（编号 → 1 开着、2 光标在闪），每刻更新。
static LOOKS: std::sync::RwLock<Vec<(u32, u8)>> = std::sync::RwLock::new(Vec::new());

pub fn set_looks(v: Vec<(u32, u8)>) {
    *LOOKS.write().unwrap() = v;
}

/// ClientPocketComputers.get(stack).getState。
pub fn pocket_look(s: &sim::item::Stack) -> u8 {
    let (Some(id), on) = sim::tech::cc::item_state(s) else { return 0 };
    LOOKS.read().unwrap().iter().find(|x| x.0 == id).map_or(on as u8, |x| x.1)
}

pub struct CcPage {
    pub pos: IVec3,
    pub id: u32,
    /// 口袋电脑（没有那格方块；拿着的那格换了就关）。
    pub pocket: bool,
    host: Host,
    kind: computer::Kind,
    out: Option<computer::Out>,
    keys: HashSet<i32>,
    last: (i32, i32),
    down: i32,
    /// 按住 Ctrl+T / S / R 多久了（-1 = 没按）。
    timers: [f32; 3],
    tick_acc: f64,
    ticks: u64,
}

impl CcPage {
    pub fn new(pos: IVec3, id: u32, pocket: bool, host: Host) -> Self {
        let kind = if pocket { computer::Kind::Pocket } else { computer::Kind::Computer };
        let out = host.get(id);
        Self { pos, id, pocket, host, kind, out, keys: HashSet::new(), last: (1, 1), down: -1, timers: [-1.0; 3], tick_acc: 0.0, ticks: 0 }
    }

    fn size(&self) -> (usize, usize) {
        self.out.as_ref().map_or(self.kind.size(), |o| (o.term.w, o.term.h))
    }

    fn is_on(&self) -> bool {
        self.out.as_ref().is_some_and(|o| o.on)
    }

    /// 屏幕左上、终端内框左上（innerX, innerY）。
    fn layout(&self, g: &Gui) -> ([f32; 2], [f32; 2]) {
        let (w, h) = self.size();
        let (tw, th) = (w as f32 * FONT_W + MARGIN * 2.0, h as f32 * FONT_H + MARGIN * 2.0);
        let (iw, ih) = (tw + BORDER * 2.0 + SIDEBAR_W, th + BORDER * 2.0);
        let left = ((g.size.0 - iw) / 2.0).floor();
        let top = ((g.size.1 - ih) / 2.0).floor();
        ([left, top], [left + SIDEBAR_W + BORDER + MARGIN, top + BORDER + MARGIN])
    }

    /// 侧栏两个按钮（开关、终止）。
    fn buttons(&self, g: &Gui) -> [[f32; 2]; 2] {
        let ([l, t], _) = self.layout(g);
        let (x, y) = (l + 3.0 + 1.0, t + BORDER + 3.0 + 2.0);
        [[x, y], [x, y + 16.0]]
    }

    fn cell(&self, g: &Gui) -> Option<(i32, i32)> {
        let (_, [ix, iy]) = self.layout(g);
        let (w, h) = self.size();
        let (mx, my) = g.mouse;
        (mx >= ix && my >= iy && mx < ix + w as f32 * FONT_W && my < iy + h as f32 * FONT_H).then(|| (((mx - ix) / FONT_W) as i32, ((my - iy) / FONT_H) as i32))
    }

    fn clamp(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let (w, h) = self.size();
        ((x + 1).clamp(1, w as i32), (y + 1).clamp(1, h as i32))
    }

    fn queue(&self, name: &str, args: Vec<Val>) {
        self.host.queue(self.id, name, args);
    }

    fn key_down(&mut self, k: i32) {
        let repeat = !self.keys.insert(k);
        self.queue("key", vec![Val::n(k), Val::Bool(repeat)]);
    }

    fn key_up(&mut self, k: i32) {
        self.keys.remove(&k);
        self.queue("key_up", vec![Val::n(k)]);
    }

    /// UserComputerInput.releaseInputs（界面关了）。
    pub fn release(&mut self) {
        for k in std::mem::take(&mut self.keys) {
            self.queue("key_up", vec![Val::n(k)]);
        }
        if self.down != -1 {
            self.queue("mouse_up", vec![Val::n(self.down), Val::n(self.last.0), Val::n(self.last.1)]);
            self.down = -1;
        }
    }

    fn turn_on(&self) {
        self.host.turn_on(self.id, self.kind, None);
    }

    pub fn input(&mut self, g: &Gui, e: In, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        match e {
            In::Key(code, text, shift, ctrl) => {
                // Screen.isPaste
                if code == KeyCode::KeyV && ctrl && !shift {
                    let b = paste().map(|s| clipboard(&s)).unwrap_or_default();
                    if !b.is_empty() {
                        self.queue("paste", vec![Val::Str(b)]);
                    }
                    return;
                }
                if ctrl {
                    match code {
                        KeyCode::KeyT if self.timers[0] < 0.0 => self.timers[0] = 0.0,
                        KeyCode::KeyS if self.timers[1] < 0.0 => self.timers[1] = 0.0,
                        KeyCode::KeyR if self.timers[2] < 0.0 => self.timers[2] = 0.0,
                        _ => {}
                    }
                }
                if let Some(k) = glfw(code)
                    && self.timers.iter().all(|&t| t < KEY_SUPPRESS_DELAY)
                {
                    self.key_down(k);
                }
                // charTyped（Ctrl 组合键 GLFW 不给字）
                if !ctrl && let Some(t) = text {
                    for ch in t.chars() {
                        let c = to_terminal(ch as u32);
                        if typable(c) && c >= 32 {
                            self.queue("char", vec![Val::Str(vec![c as u8])]);
                        }
                    }
                }
            }
            In::Commit(t) => {
                for ch in t.chars() {
                    let c = to_terminal(ch as u32);
                    if typable(c) && c >= 32 {
                        self.queue("char", vec![Val::Str(vec![c as u8])]);
                    }
                }
            }
            In::Release(code) => {
                if let Some(k) = glfw(code) {
                    self.key_up(k);
                }
                match code {
                    KeyCode::KeyT => self.timers[0] = -1.0,
                    KeyCode::KeyS => self.timers[1] = -1.0,
                    KeyCode::KeyR => self.timers[2] = -1.0,
                    KeyCode::ControlLeft | KeyCode::ControlRight => self.timers = [-1.0; 3],
                    _ => {}
                }
            }
            In::Down(b, _) => {
                let (mx, my) = g.mouse;
                let on = self.is_on();
                for (i, [x, y]) in self.buttons(g).into_iter().enumerate() {
                    if mx >= x && my >= y && mx < x + 12.0 && my < y + 12.0 && b == 0 {
                        out.push(Out::Sound("ui.button.click"));
                        match (i, on) {
                            (0, true) => self.host.shutdown(self.id),
                            (0, false) => self.turn_on(),
                            _ => self.queue("terminate", vec![]),
                        }
                        return;
                    }
                }
                let button = b as i32 + 1;
                if let Some(c) = self.cell(g)
                    && (1..=3).contains(&button)
                {
                    let (x, y) = self.clamp(c);
                    self.last = (x, y);
                    self.queue("mouse_click", vec![Val::n(button), Val::n(x), Val::n(y)]);
                    self.down = button;
                }
            }
            In::Up(b) => {
                let button = b as i32 + 1;
                if let Some(c) = self.cell(g)
                    && (1..=3).contains(&button)
                {
                    let (x, y) = self.clamp(c);
                    self.last = (x, y);
                    if self.down == button {
                        self.queue("mouse_up", vec![Val::n(button), Val::n(x), Val::n(y)]);
                        self.down = -1;
                    }
                }
            }
            In::Move => {
                if self.down != -1
                    && let Some(c) = self.cell(g)
                {
                    let (x, y) = self.clamp(c);
                    if (x, y) != self.last {
                        self.queue("mouse_drag", vec![Val::n(self.down), Val::n(x), Val::n(y)]);
                        self.last = (x, y);
                    }
                }
            }
            In::Wheel(d) => {
                if d != 0.0
                    && let Some(c) = self.cell(g)
                {
                    let (x, y) = self.clamp(c);
                    self.last = (x, y);
                    self.queue("mouse_scroll", vec![Val::n(if d < 0.0 { 1 } else { -1 }), Val::n(x), Val::n(y)]);
                }
            }
            In::Preedit(_) => {}
        }
    }

    /// 每帧：拿最新的屏幕；每刻走一下 Ctrl+T / S / R 的计时（TerminalWidget.update）。
    pub fn frame(&mut self, dt: f64) {
        if let Some(o) = self.host.get(self.id) {
            self.out = Some(o);
        }
        self.tick_acc += dt;
        while self.tick_acc >= 0.05 {
            self.tick_acc -= 0.05;
            self.ticks += 1;
            for i in 0..3 {
                let t = &mut self.timers[i];
                if *t >= 0.0 && *t < TERMINATE_TIME {
                    *t += 0.05;
                    if *t > TERMINATE_TIME {
                        match i {
                            0 => self.queue("terminate", vec![]),
                            1 => self.host.shutdown(self.id),
                            _ => self.host.reboot(self.id),
                        }
                    }
                }
            }
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let ([left, top], [ix, iy]) = self.layout(g);
        let (w, h) = self.size();
        let (tw, th) = (w as f32 * FONT_W + MARGIN * 2.0, h as f32 * FONT_H + MARGIN * 2.0);
        // renderBg：边框（九宫格，border 12）、侧栏（左 3 上 4 下 3）
        if let Some(r) = g.tex("cc/gui/border_advanced") {
            cv.nine_slice(r, ix - MARGIN - BORDER, iy - MARGIN - BORDER, tw + BORDER * 2.0, th + BORDER * 2.0, [12.0; 4], 0xFFFF_FFFF, false);
        }
        if let Some(r) = g.tex("cc/gui/sidebar_advanced") {
            cv.nine_slice(r, left, top + BORDER, SIDEBAR_W, SIDEBAR_H, [3.0, 4.0, 0.0, 3.0], 0xFFFF_FFFF, false);
        }
        match &self.out {
            Some(o) => {
                let term = o.term.clone();
                let glyphs: HashMap<u8, String> = o.glyphs.iter().cloned().collect();
                draw_terminal(g, cv, &term, ix, iy, MARGIN, self.ticks);
                draw_unicode(g, cv, &term, &glyphs, ix, iy);
            }
            // drawEmptyTerminal
            None => cv.fill(ix - MARGIN, iy - MARGIN, ix - MARGIN + tw, iy - MARGIN + th, 0xFF11_1111),
        }
        // 侧栏按钮（DynamicImageButton：悬停换图）
        let (mx, my) = g.mouse;
        let on = self.is_on();
        let mut tip = None;
        for (i, [x, y]) in self.buttons(g).into_iter().enumerate() {
            let hover = mx >= x && my >= y && mx < x + 12.0 && my < y + 12.0;
            let name = match i {
                0 if on => "turned_on",
                0 => "turned_off",
                _ => "terminate",
            };
            let path = format!("cc/gui/sprites/buttons/{name}{}", if hover { "_hover" } else { "" });
            if let Some(r) = g.tex(&path) {
                cv.blit(r, x, y, 12.0, 12.0);
            }
            if hover {
                tip = Some(match i {
                    0 if on => vec![(g.tr("gui.computercraft.tooltip.turn_off"), 0xFFFF_FFFF), (g.tr("gui.computercraft.tooltip.turn_off.key"), 0xFFAA_AAAA)],
                    0 => vec![(g.tr("gui.computercraft.tooltip.turn_on"), 0xFFFF_FFFF)],
                    _ => vec![(g.tr("gui.computercraft.tooltip.terminate"), 0xFFFF_FFFF), (g.tr("gui.computercraft.tooltip.terminate.key"), 0xFFAA_AAAA)],
                });
            }
        }
        if let Some(t) = tip {
            tooltip(g, cv, &t, mx, my, false);
        }
    }
}

fn argb(term: &Term, i: u8) -> u32 {
    0xFF00_0000 | term.render_colour(i)
}

/// FixedWidthFontRenderer.drawTerminal：底色（带四边的边距）、字、光标。`ticks` 给光标闪（每 8 刻换一次）。
pub fn draw_terminal(g: &mut Gui, cv: &mut Canvas, term: &Term, x: f32, y: f32, margin: f32, ticks: u64) {
    let (w, h) = (term.w, term.h);
    let bg = |i: usize| argb(term, 15 - colour_of(term.bgs[i], BLACK));
    let row_bg = |cv: &mut Canvas, r: usize, y0: f32, hh: f32| {
        let base = r * w;
        if margin > 0.0 {
            cv.fill(x - margin, y0, x, y0 + hh, bg(base));
            cv.fill(x + w as f32 * FONT_W, y0, x + w as f32 * FONT_W + margin, y0 + hh, bg(base + w - 1));
        }
        let mut start = 0;
        for i in 1..=w {
            if i == w || term.bgs[base + i] != term.bgs[base + start] {
                cv.fill(x + start as f32 * FONT_W, y0, x + i as f32 * FONT_W, y0 + hh, bg(base + start));
                start = i;
            }
        }
    };
    if margin > 0.0 {
        row_bg(cv, 0, y - margin, margin);
        row_bg(cv, h - 1, y + h as f32 * FONT_H, margin);
    }
    for r in 0..h {
        row_bg(cv, r, y + r as f32 * FONT_H, FONT_H);
    }
    let Some(font) = g.tex("cc/gui/term_font") else { return };
    let ch = |cv: &mut Canvas, cx: f32, cy: f32, c: u8, colour: u32| {
        if c == 0 || c == b' ' {
            return;
        }
        let (col, row) = ((c % 16) as f32, (c / 16) as f32);
        cv.blit_sub(font, cx, cy, FONT_W, FONT_H, 1.0 + col * 8.0, 1.0 + row * 11.0, FONT_W, FONT_H, colour);
    };
    for r in 0..h {
        for c in 0..w {
            let i = r * w + c;
            ch(cv, x + c as f32 * FONT_W, y + r as f32 * FONT_H, term.text[i], argb(term, 15 - colour_of(term.fgs[i], BLACK)));
        }
    }
    // drawCursor：FrameInfo.getGlobalCursorBlink
    if term.cursor_visible() && (ticks / 8) % 2 == 0 {
        ch(cv, x + term.cx as f32 * FONT_W, y + term.cy as f32 * FONT_H, b'_', argb(term, 15 - term.fg));
    }
}

/// TerminalWidgetMixin.renderUnicode：两格一个汉字（或 unicode.encode 登记的动态字 + 空格），画 12×9 的底色再居中画字。
pub fn draw_unicode(g: &mut Gui, cv: &mut Canvas, term: &Term, glyphs: &HashMap<u8, String>, x: f32, y: f32) {
    let (w, h) = (term.w, term.h);
    let scale = cv.scale;
    for r in 0..h {
        let mut c = 0;
        while c < w {
            let i = r * w + c;
            let pair = if c + 1 < w { decode_pair(term.text[i], term.text[i + 1]).map(|ch| ch.to_string()) } else { None };
            let (text, two) = match pair {
                Some(t) => (Some(t), true),
                None => match glyphs.get(&term.text[i]) {
                    Some(t) => (Some(t.clone()), c + 1 < w && term.text[i + 1] == b' '),
                    None => (None, false),
                },
            };
            if let Some(t) = text.filter(|t| !t.is_empty()) {
                let fg = argb(term, 15 - colour_of(term.fgs[i], WHITE));
                let bg = argb(term, 15 - colour_of(term.bgs[i], BLACK));
                let (cx, cy) = (x + c as f32 * FONT_W, y + r as f32 * FONT_H);
                cv.fill(cx, cy, cx + 12.0, cy + 9.0, bg);
                let gl: Vec<Glyph> = t.chars().filter_map(|ch| glyph(g, ch, scale)).collect();
                // Font.width：前进宽度加起来取整
                let width = gl.iter().map(|q| q.advance).sum::<f32>().ceil();
                let mut pen = cx + ((12.0 - width) / 2.0).trunc();
                for q in gl {
                    if q.rect.w > 0 {
                        // 基线在这行往下 7（默认字体的 ascent）
                        let (gx, gy) = (pen + q.left / scale, cy + 7.0 + q.top / scale);
                        cv.blit_sub(q.rect, gx, gy, q.w / scale, q.h / scale, 0.0, 0.0, q.w, q.h, fg);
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
