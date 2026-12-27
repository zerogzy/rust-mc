//! 多行输入框，照原版 26.3 `components/MultiLineEditBox`、`MultilineTextField`（openspec 变更 commands-display）。

use std::time::Instant;
use winit::keyboard::KeyCode;

use super::edit::{Reply, allowed, cut, utf16};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;

/// 一行多高，字离边多远。
const ROW: f32 = 9.0;
const PAD: f32 = 4.0;
const TEXT: u32 = 0xFFE0_E0E0;
const CURSOR: u32 = 0xFFD0_D0D0;

/// 折行（`StringSplitter.splitLines`）：每行从第几个字到第几个字，折在空格或换行上时那个字不算在行里。
pub fn split(g: &mut Gui, text: &[char], width: f32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut buf = [0; 4];
    while start < text.len() {
        let (mut x, mut space, mut i) = (0.0, None, start);
        let (end, next) = loop {
            let Some(&c) = text.get(i) else { break (i, i) };
            if c == '\n' {
                break (i, i + 1);
            }
            if c == ' ' {
                space = Some(i);
            }
            let w = g.text_width(c.encode_utf8(&mut buf));
            if x > 0.0 && x + w > width {
                break space.map_or((i, i), |s| (s, s + 1));
            }
            x += w;
            i += 1;
        };
        out.push((start, end));
        start = next;
    }
    out
}

pub struct Area {
    text: Vec<char>,
    cursor: usize,
    /// 选择的另一头。
    anchor: usize,
    /// 最多几个字（UTF-16）、几行。
    max: usize,
    rows: Option<usize>,
    /// 整个框的大小。
    size: [f32; 2],
    lines: Vec<(usize, usize)>,
    scroll: f32,
    focused_at: Instant,
    pub preedit: String,
}

impl Area {
    pub fn new(g: &mut Gui, text: &str, max: usize, rows: Option<usize>, size: [f32; 2]) -> Self {
        let mut a = Self { text: Vec::new(), cursor: 0, anchor: 0, max, rows, size, lines: vec![(0, 0)], scroll: 0.0, focused_at: Instant::now(), preedit: String::new() };
        // 开头的字放不下就不填（`setValue`）
        let text = cut(text.chars(), max);
        if !a.overflows(g, &text) {
            a.set(g, text);
            a.jump(a.text.len(), false);
        }
        a
    }

    pub fn size(&self) -> [f32; 2] {
        self.size
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub fn focus(&mut self) {
        self.focused_at = Instant::now();
    }

    fn inner(&self) -> f32 {
        self.size[0] - 2.0 * PAD
    }

    fn overflows(&self, g: &mut Gui, text: &[char]) -> bool {
        self.rows.is_some_and(|n| split(g, text, self.inner()).len() + (text.last() == Some(&'\n')) as usize > n)
    }

    fn set(&mut self, g: &mut Gui, text: Vec<char>) {
        self.lines = split(g, &text, self.inner());
        if text.last().is_none_or(|&c| c == '\n') {
            self.lines.push((text.len(), text.len()));
        }
        self.text = text;
    }

    fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    fn selected(&self) -> String {
        let (a, b) = self.selection();
        self.text[a..b].iter().collect()
    }

    /// 换掉选中的部分；行数会超就什么也不做（`insertText`）。返回变了没有。
    pub fn insert(&mut self, g: &mut Gui, s: &str) -> bool {
        self.preedit.clear();
        let (a, b) = self.selection();
        if s.is_empty() && a == b {
            return false;
        }
        // 选中的那些还占着位置，原版就这么算
        let room = self.max.saturating_sub(utf16(&self.text));
        let new = cut(s.chars().filter(|&c| c == '\n' || allowed(c)), room);
        let at = a + new.len();
        let mut text = self.text.clone();
        text.splice(a..b, new);
        if self.overflows(g, &text) {
            return false;
        }
        self.set(g, text);
        self.jump(at, false);
        true
    }

    fn delete(&mut self, g: &mut Gui, to: usize) -> bool {
        if self.cursor == self.anchor {
            self.anchor = to.min(self.text.len());
        }
        self.insert(g, "")
    }

    fn row(&self) -> usize {
        self.lines.iter().position(|&(a, b)| (a..=b).contains(&self.cursor)).unwrap_or(self.lines.len() - 1)
    }

    fn line(&self, i: f32) -> (usize, usize) {
        self.lines[(i.max(0.0) as usize).min(self.lines.len() - 1)]
    }

    fn jump(&mut self, i: usize, select: bool) {
        self.cursor = i.min(self.text.len());
        if !select {
            self.anchor = self.cursor;
        }
        self.focused_at = Instant::now();
        // scrollToCursor
        let h = self.size[1];
        let row = self.row() as f32;
        let mut s = self.scroll;
        if self.cursor <= self.line((s / ROW).floor()).0 {
            s = row * ROW;
        } else if self.cursor > self.line(((s + h) / ROW).floor() - 1.0).1 {
            s = row * ROW - h + ROW + 2.0 * PAD;
        }
        self.scroll_to(s);
    }

    fn max_scroll(&self) -> f32 {
        (self.lines.len() as f32 * ROW + 2.0 * PAD - self.size[1]).max(0.0)
    }

    fn scroll_to(&mut self, s: f32) {
        self.scroll = s.clamp(0.0, self.max_scroll());
    }

    /// 上一个词的开头；`from` 起的词到哪为止。
    fn word_before(&self) -> usize {
        let mut i = self.cursor.min(self.text.len().saturating_sub(1));
        while i > 0 && self.text[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !self.text[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    fn word_after(&self) -> usize {
        let mut i = self.cursor.min(self.text.len().saturating_sub(1));
        while i < self.text.len() && !self.text[i].is_whitespace() {
            i += 1;
        }
        while i < self.text.len() && self.text[i].is_whitespace() {
            i += 1;
        }
        i
    }

    fn width(&self, g: &mut Gui, a: usize, b: usize) -> f32 {
        g.text_width(&self.text[a..b.max(a)].iter().collect::<String>())
    }

    /// 一行里放得进 `x` 宽的最后一个位置（`plainSubstrByWidth`）。
    fn column(&self, g: &mut Gui, (a, b): (usize, usize), x: f32) -> usize {
        let mut i = a;
        while i < b && self.width(g, a, i + 1) <= x {
            i += 1;
        }
        i
    }

    /// 上下走一行。
    fn step(&mut self, g: &mut Gui, by: f32, select: bool) {
        let row = self.row();
        let x = self.width(g, self.lines[row].0, self.cursor) + 2.0;
        let i = self.column(g, self.line(row as f32 + by), x);
        self.jump(i, select);
    }

    /// 点在框里的 (x, y)，相对框的左上角。
    pub fn click(&mut self, g: &mut Gui, x: f32, y: f32, select: bool) {
        let line = self.line(((y - PAD + self.scroll) / ROW).floor());
        let i = self.column(g, line, (x - PAD).floor());
        self.jump(i, select);
    }

    /// 双击：选中一个词。
    pub fn select_word(&mut self) {
        let a = self.word_before();
        let b = (a..self.text.len()).find(|&i| self.text[i].is_whitespace()).unwrap_or(self.text.len());
        self.jump(a, false);
        self.jump(b, true);
    }

    pub fn key(&mut self, g: &mut Gui, code: KeyCode, text: Option<&str>, shift: bool, ctrl: bool, paste: &mut dyn FnMut() -> Option<String>) -> Reply {
        let (first, last) = self.lines[self.row()];
        let to = match code {
            KeyCode::KeyA if ctrl => {
                self.jump(0, false);
                self.jump(self.text.len(), true);
                return Reply::Moved;
            }
            KeyCode::KeyC if ctrl => return Reply::Copy(self.selected()),
            KeyCode::KeyX if ctrl => {
                let s = self.selected();
                self.insert(g, "");
                return Reply::Cut(s);
            }
            KeyCode::KeyV if ctrl => {
                if let Some(s) = paste() {
                    self.insert(g, &s);
                }
                return Reply::Changed;
            }
            KeyCode::Backspace => {
                let to = if ctrl { self.word_before() } else { self.cursor.saturating_sub(1) };
                self.delete(g, to);
                return Reply::Changed;
            }
            KeyCode::Delete => {
                let to = if ctrl { self.word_after() } else { self.cursor + 1 };
                self.delete(g, to);
                return Reply::Changed;
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                self.insert(g, "\n");
                return Reply::Changed;
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown => {
                if !ctrl {
                    self.step(g, if code == KeyCode::ArrowUp { -1.0 } else { 1.0 }, shift);
                }
                return Reply::Moved;
            }
            KeyCode::Home => if ctrl { 0 } else { first },
            KeyCode::End => if ctrl { self.text.len() } else { last },
            KeyCode::PageUp => 0,
            KeyCode::PageDown => self.text.len(),
            KeyCode::ArrowLeft => if ctrl { self.word_before() } else { self.cursor.saturating_sub(1) },
            KeyCode::ArrowRight => if ctrl { self.word_after() } else { self.cursor + 1 },
            _ => {
                let Some(t) = text.filter(|t| !ctrl && t.chars().any(|c| !c.is_control())) else { return Reply::Ignored };
                self.insert(g, t);
                return Reply::Changed;
            }
        };
        self.jump(to, shift);
        Reply::Moved
    }

    /// 画在 [x, y]。
    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, focused: bool) {
        let [w, h] = self.size;
        if let Some(s) = g.sprite(if focused { "widget/text_field_highlighted" } else { "widget/text_field" }) {
            cv.nine_slice(s, x, y, w, h, [1.0; 4], 0xFFFF_FFFF, false);
        }
        let old = cv.clip(x + 1.0, y + 1.0, x + w - 1.0, y + h - 1.0);
        let (tx, top) = (x + PAD, y + PAD - self.scroll);
        let (a, b) = self.selection();
        for (i, &(from, to)) in self.lines.iter().enumerate() {
            let ty = top + i as f32 * ROW;
            if ty + ROW < y || ty > y + h {
                continue;
            }
            g.text(cv, &self.text[from..to].iter().collect::<String>(), tx, ty, TEXT, true);
            if a != b && a <= to && b >= from {
                let x0 = tx + self.width(g, from, a.max(from));
                let x1 = if b > to { x + w - PAD } else { tx + self.width(g, from, b) };
                cv.fill(x0, ty, x1, ty + ROW, 0x8033_66FF);
            }
        }
        if focused {
            let row = self.row();
            let (cx, cy) = (tx + self.width(g, self.lines[row].0, self.cursor), top + row as f32 * ROW);
            if !self.preedit.is_empty() {
                // 拼音：盖在光标后面，带下划线
                let pw = g.text_width(&self.preedit);
                cv.fill(cx, cy - 1.0, cx + pw, cy + 10.0, 0xFF00_0000);
                g.text(cv, &self.preedit, cx, cy, TEXT, true);
                cv.fill(cx, cy + 9.0, cx + pw, cy + 10.0, TEXT);
            } else if (self.focused_at.elapsed().as_millis() / 300).is_multiple_of(2) {
                if self.cursor < self.text.len() {
                    cv.fill(cx, cy - 1.0, cx + 1.0, cy + 10.0, CURSOR);
                } else {
                    g.text(cv, "_", cx, cy, CURSOR, true);
                }
            }
        }
        cv.unclip(old);
        let max = self.max_scroll();
        if max > 0.0 {
            // 滚动条在框的右边外面
            let t = (h * h / (max + h)).floor().clamp(32.0, (h - 8.0).max(32.0));
            if let Some(r) = g.sprite("widget/scroller_background") {
                cv.nine_slice(r, x + w, y, 6.0, h, [1.0; 4], 0xFFFF_FFFF, false);
            }
            if let Some(r) = g.sprite("widget/scroller") {
                cv.nine_slice(r, x + w, y + (self.scroll * (h - t) / max).floor(), 6.0, t, [1.0; 4], 0xFFFF_FFFF, false);
            }
        }
        // 原版总有字数上限，右下角写着
        let count = g.fill("gui.multiLineEditBox.character_limit", &[&utf16(&self.text).to_string(), &self.max.to_string()]);
        let cw = g.text_width(&count);
        g.text(cv, &count, x + w - cw, y + h + 4.0, 0xFFA0_A0A0, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(g: &mut Gui, text: &str, max: usize, rows: Option<usize>) -> Area {
        Area::new(g, text, max, rows, [100.0, 26.0])
    }

    fn gui() -> Gui {
        Gui::new(None, None, "zh_cn")
    }

    fn press(a: &mut Area, g: &mut Gui, code: KeyCode, ctrl: bool) {
        a.key(g, code, None, false, ctrl, &mut || None);
    }

    #[test]
    fn splits_on_spaces_and_newlines() {
        let g = &mut gui();
        let one = g.text_width("a");
        let split = |g: &mut Gui, s: &str, n: f32| split(g, &s.chars().collect::<Vec<_>>(), one * n);
        assert_eq!(split(g, "", 5.0), []);
        assert_eq!(split(g, "aaaaaaa", 5.0), [(0, 5), (5, 7)]);
        assert_eq!(split(g, "a\n\nb\n", 5.0), [(0, 1), (2, 2), (3, 4)]);
        assert_eq!(split(g, "aa aaaa", 5.0), [(0, 2), (3, 7)], "折在空格上，空格不算在行里");
    }

    #[test]
    fn respects_limits() {
        let g = &mut gui();
        let mut a = area(g, "ab", 4, Some(2));
        a.insert(g, "cdef");
        assert_eq!(a.text(), "abcd");
        let mut a = area(g, "a", 100, Some(2));
        press(&mut a, g, KeyCode::Enter, false);
        assert_eq!(a.text(), "a\n");
        press(&mut a, g, KeyCode::Enter, false);
        assert_eq!(a.text(), "a\n", "第三行写不进");
        assert_eq!(area(g, "a\nb\nc", 100, Some(2)).text(), "", "开头的字行数超了就不填");
        a.insert(g, "x§\u{7}y");
        assert_eq!(a.text(), "a\nxy");
    }

    #[test]
    fn moves_between_lines_and_words() {
        let g = &mut gui();
        let mut a = area(g, "one two\nthree", 100, None);
        assert_eq!(a.cursor, 13);
        press(&mut a, g, KeyCode::ArrowUp, false);
        assert_eq!(a.row(), 0);
        press(&mut a, g, KeyCode::Home, false);
        assert_eq!(a.cursor, 0);
        press(&mut a, g, KeyCode::ArrowRight, true);
        assert_eq!(a.cursor, 4, "下一个词的开头");
        press(&mut a, g, KeyCode::End, false);
        assert_eq!(a.cursor, 7);
        press(&mut a, g, KeyCode::Backspace, true);
        assert_eq!(a.text(), "one \nthree");
    }

    #[test]
    fn scrolls_to_the_cursor() {
        let g = &mut gui();
        let mut a = area(g, "", 100, None);
        a.insert(g, "1\n2\n3\n4\n5");
        assert_eq!(a.scroll, a.max_scroll());
        press(&mut a, g, KeyCode::PageUp, false);
        assert_eq!(a.scroll, 0.0);
    }
}
