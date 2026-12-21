//! 森罗酒馆黑板、立牌的写字界面（TextScreen）：多行输入框（原版 MultiLineEditBox）、取消 / 完成、左中右对齐。

use std::time::Instant;

use glam::IVec3;
use sim::level::{Kind, Level, kind};
use winit::keyboard::KeyCode;

use super::Do;
use super::inside;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::guns::ui::{In, Out};

const BOX_W: f32 = 256.0;
const BOX_H: f32 = 120.0;
/// 原版 MultiLineEditBox：字离边 4 像素，一行 9 像素。
const PAD: f32 = 4.0;
const LINE: f32 = 9.0;

pub struct TextPage {
    pub pos: IVec3,
    text: Vec<char>,
    cursor: usize,
    anchor: usize,
    max: usize,
    /// 0 左 1 中 2 右。
    align: u8,
    focused: bool,
    focused_at: Instant,
    preedit: String,
    /// 往下滚了多少像素。
    scroll: f32,
    /// 上次画的时候每一行：从第几个字到第几个字、每个字左边的 x（相对字的左边）。
    rows: Vec<(usize, usize, Vec<f32>)>,
    pub field: [f32; 4],
}

impl TextPage {
    pub fn new(pos: IVec3, lv: &Level, get: &dyn Fn(IVec3) -> world::BlockId) -> Self {
        let (text, align) = lv.entities.get(&pos).and_then(|b| b.sign.as_ref()).map(|s| sim::food::kt::text_of(s)).unwrap_or(("", 1));
        let text: Vec<char> = text.chars().collect();
        let max = sim::food::kt::text_max(get(pos));
        Self { pos, cursor: text.len(), anchor: text.len(), text, max, align, focused: false, focused_at: Instant::now(), preedit: String::new(), scroll: 0.0, rows: Vec::new(), field: [0.0; 4] }
    }

    pub fn fits(id: world::BlockId) -> bool {
        matches!(kind(id), Kind::KtChalk | Kind::KtSandwich)
    }

    /// 输入框、取消、完成、左、中、右（TextScreen.init 的位置）。
    fn parts(g: &Gui) -> [[f32; 4]; 6] {
        let (x, y) = ((g.size.0 / 2.0 - 165.0).floor(), (g.size.1 / 2.0 - 80.0).floor());
        let bx = x + BOX_W + 5.0;
        [[x, y, BOX_W, BOX_H], [x, y + 135.0, 126.0, 20.0], [x + 130.0, y + 135.0, 126.0, 20.0], [bx, y + 25.0, 80.0, 20.0], [bx, y + 50.0, 80.0, 20.0], [bx, y + 75.0, 80.0, 20.0]]
    }

    fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    fn move_to(&mut self, i: usize, select: bool) {
        self.cursor = i.min(self.text.len());
        if !select {
            self.anchor = self.cursor;
        }
        self.focused_at = Instant::now();
    }

    /// 换掉选中的部分（超过字数上限的截掉；回车留着，别的控制字符去掉）。
    fn insert(&mut self, s: &str) {
        let (a, b) = self.selection();
        let room = (self.max + (b - a)).saturating_sub(self.text.len());
        let new: Vec<char> = s.chars().map(|c| if c == '\r' { '\n' } else { c }).filter(|c| *c == '\n' || !c.is_control()).take(room).collect();
        let n = new.len();
        self.preedit.clear();
        self.text.splice(a..b, new);
        self.move_to(a + n, false);
    }

    /// 光标在第几行。
    fn row_of(&self, i: usize) -> usize {
        self.rows.iter().rposition(|r| r.0 <= i).unwrap_or(0)
    }

    /// 在第 row 行离左边 x 的地方是第几个字。
    fn at_x(&self, row: usize, x: f32) -> usize {
        let Some((a, b, xs)) = self.rows.get(row) else { return self.text.len() };
        let k = xs.windows(2).position(|w| x < (w[0] + w[1]) / 2.0).unwrap_or(b - a);
        a + k.min(b - a)
    }

    fn x_of(&self, i: usize) -> f32 {
        let r = self.row_of(i);
        self.rows.get(r).map_or(0.0, |(a, _, xs)| xs.get(i - a).copied().unwrap_or(0.0))
    }

    fn done(&self, out: &mut Vec<Out>) {
        out.extend([Out::Home(Do::Text(self.pos, self.text.iter().collect(), self.align)), Out::Close]);
    }

    pub fn input(&mut self, g: &Gui, e: In, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        match e {
            In::Down(0, shift) => {
                let at = [g.mouse.0, g.mouse.1];
                let [f, no, yes, l, c, r] = Self::parts(g);
                self.focused = inside(f, at);
                if self.focused {
                    let row = (((at[1] - f[1] - PAD + self.scroll) / LINE).floor().max(0.0) as usize).min(self.rows.len().saturating_sub(1));
                    let i = self.at_x(row, at[0] - f[0] - PAD);
                    self.move_to(i, shift);
                } else if inside(no, at) {
                    out.extend([Out::Sound("ui.button.click"), Out::Close]);
                } else if inside(yes, at) {
                    out.push(Out::Sound("ui.button.click"));
                    self.done(out);
                } else if let Some(k) = [l, c, r].iter().position(|b| inside(*b, at)).filter(|&k| k as u8 != self.align) {
                    out.push(Out::Sound("ui.button.click"));
                    self.align = k as u8;
                }
            }
            In::Wheel(d) => self.scroll = (self.scroll - d * LINE * 2.0).max(0.0),
            In::Key(code, text, shift, ctrl) if self.focused => self.key(code, text, shift, ctrl, paste, out),
            In::Commit(s) if self.focused => self.insert(s),
            In::Preedit(s) if self.focused => self.preedit = s.into(),
            _ => {}
        }
    }

    fn key(&mut self, code: KeyCode, text: Option<&str>, shift: bool, ctrl: bool, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        let (a, b) = self.selection();
        match code {
            KeyCode::KeyA if ctrl => {
                self.move_to(self.text.len(), false);
                self.anchor = 0;
            }
            KeyCode::KeyC | KeyCode::KeyX if ctrl => {
                out.push(Out::Copy(self.text[a..b].iter().collect()));
                if code == KeyCode::KeyX {
                    self.insert("");
                }
            }
            KeyCode::KeyV if ctrl => {
                if let Some(s) = paste() {
                    self.insert(&s);
                }
            }
            KeyCode::Enter | KeyCode::NumpadEnter => self.insert("\n"),
            KeyCode::ArrowLeft => self.move_to(if a != b && !shift { a } else { self.cursor.saturating_sub(1) }, shift),
            KeyCode::ArrowRight => self.move_to(if a != b && !shift { b } else { self.cursor + 1 }, shift),
            KeyCode::ArrowUp | KeyCode::ArrowDown => {
                let row = self.row_of(self.cursor);
                let to = if code == KeyCode::ArrowUp { row.checked_sub(1) } else { Some(row + 1).filter(|r| *r < self.rows.len()) };
                let i = to.map_or(if code == KeyCode::ArrowUp { 0 } else { self.text.len() }, |r| self.at_x(r, self.x_of(self.cursor)));
                self.move_to(i, shift);
            }
            KeyCode::Home => {
                let i = if ctrl { 0 } else { self.rows.get(self.row_of(self.cursor)).map_or(0, |r| r.0) };
                self.move_to(i, shift);
            }
            KeyCode::End => {
                let i = if ctrl { self.text.len() } else { self.rows.get(self.row_of(self.cursor)).map_or(self.text.len(), |r| r.1) };
                self.move_to(i, shift);
            }
            KeyCode::Backspace | KeyCode::Delete => {
                if a == b {
                    self.anchor = if code == KeyCode::Backspace { self.cursor.saturating_sub(1) } else { (self.cursor + 1).min(self.text.len()) };
                }
                self.insert("");
            }
            _ => {
                if let Some(t) = text.filter(|t| !ctrl && t.chars().any(|c| !c.is_control())) {
                    self.insert(t);
                }
            }
        }
    }

    /// 按框宽分行（原版 MultilineTextField：回车换行，太长按词折，折行吃掉行首空格）。
    fn layout(&mut self, g: &mut Gui, width: f32) {
        self.rows.clear();
        let mut start = 0;
        let n = self.text.len();
        while start <= n {
            let mut xs = vec![0.0];
            let mut end = start;
            let mut last_space = None;
            while end < n && self.text[end] != '\n' {
                let w = g.text_width(&self.text[end].to_string());
                if *xs.last().unwrap() + w > width && end > start {
                    if let Some(s) = last_space.filter(|&s| s > start && self.text[end] != ' ') {
                        xs.truncate(s - start + 1);
                        end = s;
                    }
                    break;
                }
                if self.text[end] == ' ' {
                    last_space = Some(end + 1);
                }
                xs.push(xs.last().unwrap() + w);
                end += 1;
            }
            self.rows.push((start, end, xs));
            if end >= n {
                break;
            }
            start = if self.text[end] == '\n' { end + 1 } else { end };
            if start > n {
                break;
            }
            if start == n && self.text[n - 1] == '\n' {
                self.rows.push((n, n, vec![0.0]));
                break;
            }
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let [f, no, yes, l, c, r] = Self::parts(g);
        self.field = f;
        let [x, y, w, h] = f;
        self.layout(g, w - PAD * 2.0);
        // AbstractScrollWidget.renderBorder：选中白框、没选中灰框，里面黑底
        cv.fill(x, y, x + w, y + h, if self.focused { 0xFFFF_FFFF } else { 0xFFA0_A0A0 });
        cv.fill(x + 1.0, y + 1.0, x + w - 1.0, y + h - 1.0, 0xFF00_0000);
        // 光标那一行总在框里
        let crow = self.row_of(self.cursor) as f32;
        let inner = h - PAD * 2.0;
        self.scroll = self.scroll.min((crow * LINE).max(0.0)).max(crow * LINE + LINE - inner);
        self.scroll = self.scroll.clamp(0.0, (self.rows.len() as f32 * LINE - inner).max(0.0));
        let (tx, ty) = (x + PAD, y + PAD - self.scroll);
        if self.text.is_empty() && !self.focused {
            let hint = g.tr("gui.kaleidoscope_tavern.text.edit.placeholder");
            for (i, s) in g.wrap(&hint, w - PAD * 2.0).iter().enumerate() {
                g.text(cv, s, tx, y + PAD + i as f32 * LINE, 0xCCE0_E0E0, false);
            }
        } else {
            let old = cv.clip(x + 1.0, y + 1.0, x + w - 1.0, y + h - 1.0);
            let (sa, sb) = self.selection();
            let blink = self.focused && (self.focused_at.elapsed().as_millis() / 300).is_multiple_of(2);
            for (i, (a, b, xs)) in self.rows.clone().iter().enumerate() {
                let ly = ty + i as f32 * LINE;
                if ly + LINE < y || ly > y + h {
                    continue;
                }
                let s: String = self.text[*a..*b].iter().collect();
                g.text(cv, &s, tx, ly, 0xFFE0_E0E0, false);
                // 选中的字：原版是反色，这里用一层蓝
                if self.focused && sa != sb && sa <= *b && sb >= *a {
                    let (p, q) = (sa.max(*a) - a, sb.min(*b) - a);
                    cv.fill(tx + xs[p], ly - 1.0, tx + xs[q], ly + LINE, 0x8000_00FF);
                }
                if self.focused && self.cursor >= *a && self.cursor <= *b && self.row_of(self.cursor) == i {
                    let cx = tx + xs[self.cursor - a];
                    if !self.preedit.is_empty() {
                        let pw = g.text_width(&self.preedit);
                        cv.fill(cx, ly - 1.0, cx + pw, ly + LINE, 0xFF00_0000);
                        let p = self.preedit.clone();
                        g.text(cv, &p, cx, ly, 0xFFE0_E0E0, false);
                    } else if blink {
                        if self.cursor == self.text.len() {
                            g.text(cv, "_", cx, ly, 0xFFD0_D0D0, false);
                        } else {
                            cv.fill(cx, ly - 1.0, cx + 1.0, ly + LINE, 0xFFD0_D0D0);
                        }
                    }
                }
            }
            cv.unclip(old);
        }
        // 字数（gui.multiLineEditBox.character_limit）
        let count = format!("{}/{}", self.text.len(), self.max);
        let cw = g.text_width(&count);
        g.text(cv, &count, x + w - cw, y + h + 4.0, 0xFFA0_A0A0, true);
        let (cancel, done) = (g.tr("gui.cancel"), g.tr("gui.done"));
        g.button(cv, &cancel, no);
        g.button(cv, &done, yes);
        for (k, b) in [l, c, r].into_iter().enumerate() {
            let label = g.tr(&format!("gui.kaleidoscope_tavern.text.edit.text_alignment.{}", ["left", "center", "right"][k]));
            if k as u8 == self.align {
                let [bx, by, bw, bh] = b;
                if let Some(s) = g.sprite("widget/button_disabled") {
                    cv.nine_slice(s, bx, by, bw, bh, [3.0; 4], 0xFFFF_FFFF, false);
                }
                let tw = g.text_width(&label);
                g.text(cv, &label, bx + ((bw - tw) / 2.0).floor(), by + 6.0, 0xFFA0_A0A0, true);
            } else {
                g.button(cv, &label, b);
            }
        }
    }
}
