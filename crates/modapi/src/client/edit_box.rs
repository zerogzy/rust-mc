//! 单行输入框（照 26.3 `EditBox`）：光标、选择、按词移动、复制粘贴。界面自己摆、自己画（openspec 变更 diorama-mod，design.md D3）。

use super::GuiGraphics;
use super::key::KeyInput;
use super::screen::ScreenCtx;
use std::time::Instant;

const KEY_A: i32 = 4;
const KEY_C: i32 = 6;
const KEY_V: i32 = 25;
const KEY_X: i32 = 27;
const BACKSPACE: i32 = 42;
const HOME: i32 = 74;
const DELETE: i32 = 76;
const END: i32 = 77;
const RIGHT: i32 = 79;
const LEFT: i32 = 80;

pub struct EditBox {
    text: Vec<char>,
    cursor: usize,
    /// 选择的另一头。
    anchor: usize,
    /// 从第几个字开始显示。
    first: usize,
    max: usize,
    focused_at: Instant,
    /// 输入法正在拼的字，由界面的 [`preedit`](super::screen::Screen::preedit) 填进来。
    pub preedit: String,
    /// 字的颜色（照 `setTextColor`）。
    pub color: u32,
}

impl EditBox {
    /// `max` 照 `setMaxLength`。
    pub fn new(text: &str, max: usize) -> Self {
        let text: Vec<char> = text.chars().take(max).collect();
        Self { cursor: text.len(), anchor: text.len(), text, first: 0, max, focused_at: Instant::now(), preedit: String::new(), color: 0xFFE0_E0E0 }
    }

    /// 照 `getValue`。
    pub fn value(&self) -> String {
        self.text.iter().collect()
    }

    /// 刚选中：光标从亮的开始闪。
    pub fn focus(&mut self) {
        self.focused_at = Instant::now();
    }

    fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    /// 选中的字（照 `getHighlighted`）。
    fn highlighted(&self) -> String {
        let (a, b) = self.selection();
        self.text[a..b].iter().collect()
    }

    fn move_to(&mut self, i: usize, select: bool) {
        self.cursor = i.min(self.text.len());
        if !select {
            self.anchor = self.cursor;
        }
        self.focused_at = Instant::now();
    }

    /// 替换选中的部分（照 `insertText`）。控制字符去掉，超长截断。
    pub fn insert_text(&mut self, s: &str) {
        let (a, b) = self.selection();
        let room = self.max + (b - a) - self.text.len();
        let new: Vec<char> = s.chars().filter(|c| !c.is_control()).take(room).collect();
        let n = new.len();
        self.preedit.clear();
        self.text.splice(a..b, new);
        self.move_to(a + n, false);
    }

    /// 往左、往右一个词的位置（照 `getWordPosition`）。
    fn word(&self, dir: i32) -> usize {
        let mut i = self.cursor;
        if dir < 0 {
            while i > 0 && self.text[i - 1] == ' ' {
                i -= 1;
            }
            while i > 0 && self.text[i - 1] != ' ' {
                i -= 1;
            }
        } else {
            while i < self.text.len() && self.text[i] != ' ' {
                i += 1;
            }
            while i < self.text.len() && self.text[i] == ' ' {
                i += 1;
            }
        }
        i
    }

    /// 照 `keyPressed`；打字走 [`insert_text`](Self::insert_text)。返回用掉没有。
    pub fn key_pressed(&mut self, k: &KeyInput, cx: &mut ScreenCtx) -> bool {
        let (shift, ctrl) = (k.mods.shift, k.mods.ctrl);
        let to = |e: &Self, dir: i32| match (ctrl, dir) {
            (true, d) => e.word(d),
            (_, -1) => e.cursor.saturating_sub(1),
            _ => (e.cursor + 1).min(e.text.len()),
        };
        match k.key {
            KEY_A if ctrl => {
                self.move_to(self.text.len(), false);
                self.anchor = 0;
            }
            KEY_C if ctrl => cx.screens.set_clipboard(self.highlighted()),
            KEY_X if ctrl => {
                cx.screens.set_clipboard(self.highlighted());
                self.insert_text("");
            }
            KEY_V if ctrl => {
                if let Some(s) = (cx.clipboard)() {
                    self.insert_text(&s);
                }
            }
            LEFT | RIGHT => {
                let i = to(self, if k.key == LEFT { -1 } else { 1 });
                self.move_to(i, shift);
            }
            HOME => self.move_to(0, shift),
            END => self.move_to(self.text.len(), shift),
            BACKSPACE | DELETE => {
                if self.cursor == self.anchor {
                    self.anchor = to(self, if k.key == BACKSPACE { -1 } else { 1 });
                }
                self.insert_text("");
            }
            _ => return false,
        }
        true
    }

    fn width(&self, w: &mut dyn FnMut(&str) -> i32, a: usize, b: usize) -> i32 {
        w(&self.text[a..b].iter().collect::<String>())
    }

    /// 点在离框左边 `x` 像素的地方，光标挪过去（照 `onClick`）。
    pub fn click(&mut self, font_width: &mut dyn FnMut(&str) -> i32, x: f64) {
        let (mut i, mut at) = (self.first, 4.0);
        while i < self.text.len() {
            let w = font_width(&self.text[i].to_string()) as f64;
            if x < at + w / 2.0 {
                break;
            }
            at += w;
            i += 1;
        }
        self.move_to(i, false);
    }

    /// 画在 `[x, y, w, h]`，带底框；没选中又没有字时写 `hint`（照 `setHint`）。
    pub fn render(&mut self, g: &mut dyn GuiGraphics, [x, y, w, h]: [i32; 4], focused: bool, hint: &str) {
        g.blit_sprite(if focused { "minecraft:widget/text_field_highlighted" } else { "minecraft:widget/text_field" }, x, y, w, h, 0xFFFF_FFFF);
        self.render_bare(g, [x, y, w, h], focused, hint);
    }

    /// 同 [`render`](Self::render)，不画底框（照 `setBordered(false)`，字的位置不变）。
    pub fn render_bare(&mut self, g: &mut dyn GuiGraphics, [x, y, w, h]: [i32; 4], focused: bool, hint: &str) {
        // 让光标总在框里
        let inner = w - 10;
        self.first = self.first.min(self.cursor);
        while self.width(&mut |s| g.text_width(s), self.first, self.cursor) > inner {
            self.first += 1;
        }
        while self.first > 0 && self.width(&mut |s| g.text_width(s), self.first - 1, self.text.len()) <= inner {
            self.first -= 1;
        }
        let (tx, ty) = (x + 4, y + (h - 8) / 2);
        if self.text.is_empty() && !focused {
            g.text(hint, tx, ty, 0xFFAA_AAAA, true);
            return;
        }
        g.enable_scissor(x + 1, y, x + w - 1, y + h);
        let s: String = self.text[self.first..].iter().collect();
        g.text(&s, tx, ty, self.color, true);
        if focused {
            let (a, b) = self.selection();
            if a != b {
                let x0 = tx + self.width(&mut |s| g.text_width(s), self.first, a.max(self.first));
                let x1 = tx + self.width(&mut |s| g.text_width(s), self.first, b.max(self.first));
                g.fill(x0, ty - 1, x1, ty + 10, 0x8033_66FF);
            }
            let cx = tx + self.width(&mut |s| g.text_width(s), self.first, self.cursor);
            if !self.preedit.is_empty() {
                // 拼音：盖在光标后面，带下划线
                let pw = g.text_width(&self.preedit);
                g.fill(cx, ty - 1, cx + pw, ty + 10, 0xFF00_0000);
                g.text(&self.preedit, cx, ty, 0xFFE0_E0E0, true);
                g.fill(cx, ty + 9, cx + pw, ty + 10, 0xFFE0_E0E0);
            } else if (self.focused_at.elapsed().as_millis() / 300).is_multiple_of(2) {
                if self.cursor < self.text.len() {
                    g.fill(cx, ty - 1, cx + 1, ty + 10, 0xFFE0_E0E0);
                } else {
                    g.text("_", cx, ty, 0xFFE0_E0E0, true);
                }
            }
        }
        g.disable_scissor();
    }
}

#[cfg(test)]
mod tests {
    use super::super::key::Mods;
    use super::super::screen::Screens;
    use super::*;

    #[test]
    fn editing() {
        let screens = Screens::default();
        let mut widgets = Vec::new();
        let mut paste = || Some("粘\n贴".to_owned());
        let mut cx = ScreenCtx { width: 320, height: 240, widgets: &mut widgets, font_width: &mut |s| s.chars().count() as i32 * 6, screens: &screens, inventory_key: None, clipboard: &mut paste };
        let ctrl = Mods { ctrl: true, ..Default::default() };
        let shift = Mods { shift: true, ..Default::default() };
        let mut e = EditBox::new("ab cd", 8);
        assert!(e.key_pressed(&KeyInput::new(BACKSPACE, ctrl), &mut cx));
        assert_eq!(e.value(), "ab ", "Ctrl+退格删一个词");
        e.key_pressed(&KeyInput::new(KEY_V, ctrl), &mut cx);
        assert_eq!(e.value(), "ab 粘贴");
        e.insert_text("xyzxyz");
        assert_eq!(e.value(), "ab 粘贴xyz", "最多 8 个字");
        e.key_pressed(&KeyInput::new(HOME, shift), &mut cx);
        e.key_pressed(&KeyInput::new(KEY_X, ctrl), &mut cx);
        assert_eq!(e.value(), "");
        assert_eq!(screens.take_clipboard().as_deref(), Some("ab 粘贴xyz"));
        assert!(!e.key_pressed(&KeyInput::new(KEY_X, Mods::default()), &mut cx), "没按 Ctrl 的 X 是打字，不归这里");
    }

    #[test]
    fn click_puts_cursor() {
        let mut e = EditBox::new("abc", 8);
        e.click(&mut |s| s.chars().count() as i32 * 6, 4.0 + 7.0);
        e.insert_text("-");
        assert_eq!(e.value(), "a-bc");
    }
}
