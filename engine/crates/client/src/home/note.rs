//! 包裹的留言框：自动折行，最多 5 行。

use sim::furniture::bench::NOTE;
use winit::keyboard::KeyCode;

use crate::gui::Gui;
use crate::gui::canvas::Canvas;

pub struct Note {
    text: Vec<char>,
    cursor: usize,
    width: f32,
    pub on: bool,
    pub preedit: String,
}

impl Note {
    pub fn new(width: f32) -> Self {
        Self { text: Vec::new(), cursor: 0, width, on: false, preedit: String::new() }
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    /// 每一行：从第几个字开始、写着什么。
    fn lines(&self, g: &mut Gui, text: &[char]) -> Vec<(usize, String)> {
        let mut out = vec![(0, String::new())];
        let mut space = None; // 这一行最后一个空格后面
        let mut w = 0.0;
        for (i, &c) in text.iter().enumerate() {
            if c == '\n' {
                out.push((i + 1, String::new()));
                (w, space) = (0.0, None);
                continue;
            }
            let cw = g.text_width(&c.to_string());
            if w + cw > self.width {
                let from = space.take().filter(|_| c != ' ').unwrap_or(i);
                let (start, line) = out.last_mut().unwrap();
                *line = text[*start..from].iter().collect();
                let rest: String = text[from..i].iter().collect();
                w = g.text_width(&rest);
                out.push((from, rest));
            }
            w += cw;
            out.last_mut().unwrap().1.push(c);
            if c == ' ' {
                space = Some(i + 1);
            }
        }
        out
    }

    pub fn insert(&mut self, g: &mut Gui, s: &str) {
        self.preedit.clear();
        let new: Vec<char> = s.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
        let mut t = self.text.clone();
        t.splice(self.cursor..self.cursor, new.iter().copied());
        if t.len() <= NOTE && self.lines(g, &t).len() <= 5 {
            (self.text, self.cursor) = (t, self.cursor + new.len());
        }
    }

    pub fn key(&mut self, g: &mut Gui, code: KeyCode, text: Option<&str>, ctrl: bool, paste: &mut dyn FnMut() -> Option<String>) {
        match code {
            KeyCode::Backspace => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.text.remove(self.cursor);
                }
            }
            KeyCode::Delete => {
                if self.cursor < self.text.len() {
                    self.text.remove(self.cursor);
                }
            }
            KeyCode::ArrowLeft => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::ArrowRight => self.cursor = (self.cursor + 1).min(self.text.len()),
            KeyCode::ArrowUp | KeyCode::ArrowDown => {
                let (x, row) = self.caret(g);
                let y = row as f32 + if code == KeyCode::ArrowUp { -1.0 } else { 1.0 };
                if y >= 0.0 {
                    self.click(g, x, y * 9.0 + 1.0);
                }
            }
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Enter | KeyCode::NumpadEnter => self.insert(g, "\n"),
            KeyCode::KeyV if ctrl => {
                if let Some(s) = paste() {
                    self.insert(g, &s);
                }
            }
            _ => {
                if let Some(t) = text.filter(|t| !ctrl && t.chars().any(|c| !c.is_control())) {
                    self.insert(g, t);
                }
            }
        }
    }

    /// 光标在哪：(离左边多远, 第几行)。
    fn caret(&self, g: &mut Gui) -> (f32, usize) {
        let l = self.lines(g, &self.text);
        let k = l.iter().rposition(|l| l.0 <= self.cursor).unwrap_or(0);
        let s: String = self.text[l[k].0..self.cursor].iter().collect();
        (g.text_width(&s), k)
    }

    pub fn click(&mut self, g: &mut Gui, x: f32, y: f32) {
        let l = self.lines(g, &self.text);
        let (start, line) = &l[((y / 9.0).max(0.0) as usize).min(l.len() - 1)];
        let mut at = 0.0;
        self.cursor = *start;
        for c in line.chars() {
            let w = g.text_width(&c.to_string());
            if x < at + w / 2.0 {
                break;
            }
            at += w;
            self.cursor += 1;
        }
    }

    pub fn draw(&self, g: &mut Gui, cv: &mut Canvas, x: f32, y: f32) {
        if self.text.is_empty() && !self.on {
            let s = g.tr("furniture.enter_message");
            return g.text(cv, &s, x, y, 0xFF80_8080, false);
        }
        for (i, (_, s)) in self.lines(g, &self.text).iter().enumerate() {
            g.text(cv, s, x, y + i as f32 * 9.0, 0xFFE0_E0E0, false);
        }
        if self.on {
            let (cx, row) = self.caret(g);
            let (cx, cy) = (x + cx, y + row as f32 * 9.0);
            if !self.preedit.is_empty() {
                let w = g.text_width(&self.preedit);
                cv.fill(cx, cy - 1.0, cx + w, cy + 9.0, 0xFF00_0000);
                g.text(cv, &self.preedit, cx, cy, 0xFFE0_E0E0, false);
            } else if (super::millis() / 300).is_multiple_of(2) {
                cv.fill(cx, cy - 1.0, cx + 1.0, cy + 9.0, 0xFFD0_D0D0);
            }
        }
    }
}
