//! 单行输入框（原版 EditBox）：光标、选择、按词移动、复制粘贴。

use std::time::Instant;
use winit::keyboard::KeyCode;

use crate::gui::Gui;
use crate::gui::canvas::Canvas;

pub struct Edit {
    text: Vec<char>,
    cursor: usize,
    /// 选择的另一头。
    anchor: usize,
    /// 从第几个字开始显示。
    first: usize,
    max: usize,
    focused_at: Instant,
    pub preedit: String,
    pub color: u32,
    /// 密码：画成星号，不能复制、剪切。
    secret: bool,
}

pub enum Reply {
    Ignored,
    Moved,
    Changed,
    Copy(String),
    /// 剪切：文字也变了。
    Cut(String),
}

/// 有几个 UTF-16 单位：原版的长度都这么算。
pub(super) fn utf16(s: &[char]) -> usize {
    s.iter().map(|c| c.len_utf16()).sum()
}

/// 前 `room` 个 UTF-16 单位。
pub(super) fn cut(text: impl Iterator<Item = char>, room: usize) -> Vec<char> {
    let mut n = 0;
    text.take_while(|c| {
        n += c.len_utf16();
        n <= room
    })
    .collect()
}

/// 能不能写进输入框（`StringUtil.isAllowedChatCharacter`）。
pub(super) fn allowed(c: char) -> bool {
    c >= ' ' && c != '\u{7f}' && c != '§'
}

impl Edit {
    pub fn new(text: &str, max: usize) -> Self {
        let text = cut(text.chars(), max);
        Self { cursor: text.len(), anchor: text.len(), text, first: 0, max, focused_at: Instant::now(), preedit: String::new(), color: 0xFFE0_E0E0, secret: false }
    }

    /// 密码框。
    pub fn secret(max: usize) -> Self {
        Self { secret: true, ..Self::new("", max) }
    }

    /// 画出来的样子。
    fn shown(&self, a: usize, b: usize) -> String {
        if self.secret { "*".repeat(b - a) } else { self.text[a..b].iter().collect() }
    }

    fn shown_preedit(&self) -> String {
        if self.secret { "*".repeat(self.preedit.chars().count()) } else { self.preedit.clone() }
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub fn focus(&mut self) {
        self.focused_at = Instant::now();
    }

    fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    fn selected(&self) -> String {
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

    /// 替换选中的部分。`§` 和控制字符去掉，超长截断；长度按 UTF-16 算，同原版。
    pub fn insert(&mut self, s: &str) {
        let (a, b) = self.selection();
        let room = self.max + utf16(&self.text[a..b]) - utf16(&self.text);
        let new = cut(s.chars().filter(|&c| allowed(c)), room);
        let n = new.len();
        self.preedit.clear();
        self.text.splice(a..b, new);
        self.move_to(a + n, false);
    }

    /// 往左 / 右一个词的位置。
    fn word(&self, dir: i32) -> usize {
        // 停在哪会露出密码里的空格
        if self.secret {
            return if dir < 0 { 0 } else { self.text.len() };
        }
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

    pub fn key(&mut self, code: KeyCode, text: Option<&str>, shift: bool, ctrl: bool, paste: &mut dyn FnMut() -> Option<String>) -> Reply {
        let to = |e: &Self, dir: i32| match (ctrl, dir) {
            (true, d) => e.word(d),
            (_, -1) => e.cursor.saturating_sub(1),
            _ => (e.cursor + 1).min(e.text.len()),
        };
        match code {
            KeyCode::KeyA if ctrl => {
                self.move_to(self.text.len(), false);
                self.anchor = 0;
                Reply::Moved
            }
            KeyCode::KeyC | KeyCode::KeyX if ctrl && self.secret => Reply::Moved,
            KeyCode::KeyC if ctrl => Reply::Copy(self.selected()),
            KeyCode::KeyX if ctrl => {
                let s = self.selected();
                self.insert("");
                Reply::Cut(s)
            }
            KeyCode::KeyV if ctrl => {
                if let Some(s) = paste() {
                    self.insert(&s);
                }
                Reply::Changed
            }
            KeyCode::ArrowLeft | KeyCode::ArrowRight => {
                let i = to(self, if code == KeyCode::ArrowLeft { -1 } else { 1 });
                self.move_to(i, shift);
                Reply::Moved
            }
            KeyCode::Home => {
                self.move_to(0, shift);
                Reply::Moved
            }
            KeyCode::End => {
                self.move_to(self.text.len(), shift);
                Reply::Moved
            }
            KeyCode::Backspace | KeyCode::Delete => {
                if self.cursor == self.anchor {
                    self.anchor = to(self, if code == KeyCode::Backspace { -1 } else { 1 });
                }
                self.insert("");
                Reply::Changed
            }
            _ => match text.filter(|t| !ctrl && t.chars().any(|c| !c.is_control())) {
                Some(t) => {
                    self.insert(t);
                    Reply::Changed
                }
                None => Reply::Ignored,
            },
        }
    }

    /// 点在框里的 x 处（相对文字左边）。
    pub fn click(&mut self, g: &mut Gui, x: f32, select: bool) {
        let mut i = self.first;
        let mut at = 0.0;
        while i < self.text.len() {
            let w = g.text_width(&self.shown(i, i + 1));
            if x < at + w / 2.0 {
                break;
            }
            at += w;
            i += 1;
        }
        self.move_to(i, select);
    }

    fn width(&self, g: &mut Gui, a: usize, b: usize) -> f32 {
        g.text_width(&self.shown(a, b))
    }

    /// 只画光标、选中的字和正在拼的字（告示牌用，文字自己画）。
    pub fn draw_cursor(&self, g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, color: u32) {
        let cx = x + self.width(g, 0, self.cursor);
        let (a, b) = self.selection();
        if a != b {
            let (x0, x1) = (x + self.width(g, 0, a), x + self.width(g, 0, b));
            cv.fill(x0, y - 1.0, x1, y + 9.0, 0x8033_66FF);
        }
        if !self.preedit.is_empty() {
            let w = g.text_width(&self.preedit);
            cv.fill(cx, y - 1.0, cx + w, y + 9.0, 0xFF00_0000);
            g.text(cv, &self.preedit, cx, y, 0xFFE0_E0E0, false);
        } else if (self.focused_at.elapsed().as_millis() / 300).is_multiple_of(2) {
            if self.cursor < self.text.len() {
                cv.fill(cx, y - 1.0, cx + 1.0, y + 9.0, color);
            } else {
                g.text(cv, "_", cx, y, color, false);
            }
        }
    }

    /// 画在 r = [x, y, w, h]。
    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, r: [f32; 4], focused: bool, hint: &str) {
        let [x, y, w, h] = r;
        if let Some(s) = g.sprite(if focused { "widget/text_field_highlighted" } else { "widget/text_field" }) {
            cv.nine_slice(s, x, y, w, h, [1.0; 4], 0xFFFF_FFFF, false);
        }
        self.draw_bare(g, cv, r, focused, hint);
    }

    /// 不画底框，只画里面的字（字离左边 4 像素）。
    pub fn draw_bare(&mut self, g: &mut Gui, cv: &mut Canvas, [x, y, w, h]: [f32; 4], focused: bool, hint: &str) {
        let inner = w - 8.0;
        // 让光标总在框里
        self.first = self.first.min(self.cursor);
        while self.width(g, self.first, self.cursor) > inner - 2.0 {
            self.first += 1;
        }
        while self.first > 0 && self.width(g, self.first - 1, self.text.len()) <= inner - 2.0 {
            self.first -= 1;
        }
        let (tx, ty) = (x + 4.0, y + ((h - 8.0) / 2.0).floor());
        let blink = focused && (self.focused_at.elapsed().as_millis() / 300).is_multiple_of(2);
        if self.text.is_empty() && !focused {
            g.text(cv, hint, tx, ty, 0xFFAA_AAAA, true);
            return;
        }
        let old = cv.clip(x + 1.0, y, x + w - 1.0, y + h);
        g.text(cv, &self.shown(self.first, self.text.len()), tx, ty, self.color, true);
        let (a, b) = self.selection();
        if focused && a != b {
            let x0 = tx + self.width(g, self.first, a.max(self.first));
            let x1 = tx + self.width(g, self.first, b.max(self.first));
            cv.fill(x0, ty - 1.0, x1, ty + 10.0, 0x8033_66FF);
        }
        if focused && !self.preedit.is_empty() {
            // 拼音：盖在光标后面，带下划线
            let cx = tx + self.width(g, self.first, self.cursor);
            let p = self.shown_preedit();
            let pw = g.text_width(&p);
            cv.fill(cx, ty - 1.0, cx + pw, ty + 10.0, 0xFF00_0000);
            g.text(cv, &p, cx, ty, 0xFFE0_E0E0, true);
            cv.fill(cx, ty + 9.0, cx + pw, ty + 10.0, 0xFFE0_E0E0);
        } else if blink {
            let cx = tx + self.width(g, self.first, self.cursor);
            if self.cursor < self.text.len() {
                cv.fill(cx, ty - 1.0, cx + 1.0, ty + 10.0, 0xFFE0_E0E0);
            } else {
                g.text(cv, "_", cx, ty, 0xFFE0_E0E0, true);
            }
        }
        cv.unclip(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing() {
        let mut e = Edit::new("ab cd", 8);
        let mut clip = || Some("粘\n贴".to_string());
        e.key(KeyCode::Backspace, None, false, true, &mut clip); // Ctrl+退格：删一个词
        assert_eq!(e.text(), "ab ");
        e.key(KeyCode::KeyV, None, false, true, &mut clip);
        assert_eq!(e.text(), "ab 粘贴");
        e.key(KeyCode::KeyX, Some("xyzxyz"), false, false, &mut clip);
        assert_eq!(e.text(), "ab 粘贴xyz"); // 最多 8 个字
        e.key(KeyCode::Home, None, true, false, &mut clip);
        assert!(matches!(e.key(KeyCode::KeyX, None, false, true, &mut clip), Reply::Cut(s) if s == "ab 粘贴xyz"));
        assert_eq!(e.text(), "");
        e.key(KeyCode::Delete, None, false, false, &mut clip);
        assert_eq!(e.text(), "");
    }
}
