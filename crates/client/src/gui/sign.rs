//! 写告示牌（AbstractSignEditScreen）：四行字，上下 / 回车换行，每行宽度有上限。

use super::Gui;
use super::canvas::Canvas;
use super::menu::edit::{Edit, Reply};
use glam::IVec3;
use winit::keyboard::KeyCode;
use world::BlockId;
use world::blocks::reg;

pub struct SignEdit {
    pub pos: IVec3,
    pub back: bool,
    lines: [Edit; 4],
    line: usize,
    hanging: bool,
    wood: String,
    /// 立着的（有杆子）还是贴墙的。
    post: bool,
    color: u32,
}

impl SignEdit {
    pub fn new(pos: IVec3, back: bool, block: BlockId, sign: Option<&sim::level::Sign>) -> Self {
        let n = reg().block(block).name;
        let hanging = n.contains("hanging");
        let canvas = n.contains("canvas_sign");
        // 背景图：原版 gui/(hanging_)signs/<木头>；农夫乐事帆布的 fd/gui/(hanging_)signs/canvas[_<颜色>]
        let wood = if canvas {
            let dye = ["_wall_hanging_canvas_sign", "_hanging_canvas_sign", "_canvas_wall_sign", "_canvas_sign"].iter().find_map(|e| n.strip_suffix(e));
            format!("fd/gui/{}/canvas{}", if hanging { "hanging_signs" } else { "signs" }, dye.map_or(String::new(), |d| format!("_{d}")))
        } else {
            let w = ["_wall_hanging_sign", "_hanging_sign", "_wall_sign", "_sign"].iter().find_map(|e| n.strip_suffix(e)).unwrap_or("oak");
            format!("gui/{}/{w}", if hanging { "hanging_signs" } else { "signs" })
        };
        let i = back as usize;
        let text = sign.map(|s| s.text[i].clone()).unwrap_or_default();
        Self {
            pos,
            back,
            lines: text.map(|t| Edit::new(&t, 90)),
            line: 0,
            hanging,
            wood,
            post: !n.contains("wall"),
            color: sign.map_or(0xFF00_0000, |s| text_color(s, i, canvas).0),
        }
    }

    pub fn text(&self) -> [String; 4] {
        std::array::from_fn(|i| self.lines[i].text())
    }

    /// 返回 Some(文字) = 要复制；改动超宽就退回去。
    pub fn key(&mut self, g: &mut Gui, code: KeyCode, text: Option<&str>, shift: bool, ctrl: bool, paste: &mut dyn FnMut() -> Option<String>) -> Option<String> {
        match code {
            KeyCode::ArrowUp => self.line = (self.line + 3) % 4,
            KeyCode::ArrowDown | KeyCode::Enter | KeyCode::NumpadEnter => self.line = (self.line + 1) % 4,
            _ => {
                let was = self.lines[self.line].text();
                let r = self.lines[self.line].key(code, text, shift, ctrl, paste);
                self.limit(g, was);
                if let Reply::Copy(s) | Reply::Cut(s) = r {
                    return Some(s);
                }
            }
        }
        None
    }

    pub fn ime(&mut self, g: &mut Gui, t: &str) {
        let e = &mut self.lines[self.line];
        let was = e.text();
        e.preedit.clear();
        e.insert(t);
        self.limit(g, was);
    }

    pub fn preedit(&mut self, t: &str) {
        self.lines[self.line].preedit = t.into();
    }

    fn limit(&mut self, g: &mut Gui, was: String) {
        let max = if self.hanging { 60.0 } else { 90.0 };
        if g.text_width(&self.lines[self.line].text()) > max {
            self.lines[self.line] = Edit::new(&was, 90);
        }
    }

    fn done(g: &Gui) -> [f32; 4] {
        [(g.size.0 / 2.0).floor() - 100.0, (g.size.1 / 4.0).floor() + 144.0, 200.0, 20.0]
    }

    /// 点了“完成”？
    pub fn click(&self, g: &Gui) -> bool {
        let [x, y, w, h] = Self::done(g);
        g.mouse.0 >= x && g.mouse.1 >= y && g.mouse.0 < x + w && g.mouse.1 < y + h
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let (w, h) = g.size;
        cv.gradient(0.0, 0.0, w, h, 0xC010_1010, 0xD010_1010);
        let cx = (w / 2.0).floor();
        let t = g.tr(if self.hanging { "hanging_sign.edit" } else { "sign.edit" });
        let tw = g.text_width(&t);
        g.text(cv, &t, cx - (tw / 2.0).floor(), 40.0, 0xFFFF_FFFF, true);
        let (mid, step) = if self.hanging { (125.0, 9.0) } else { (90.0, 10.0) };
        if self.hanging {
            if let Some(r) = g.tex(&self.wood) {
                cv.blit(r, cx - 36.0, mid - 13.0 - 36.0, 72.0, 72.0);
            }
        } else if let Some(r) = g.tex(&self.wood) {
            // 24×26：上面 12 行是牌子，下面是杆子（贴墙的没有）
            let (k, rows) = (62.5 / 16.0, if self.post { 26.0 } else { 12.0 });
            cv.blit_sub(r, cx - 12.0 * k, 66.0, 24.0 * k, rows * k, 0.0, 0.0, 24.0, rows, 0xFFFF_FFFF);
        }
        for i in 0..4 {
            let s = self.lines[i].text();
            let tw = g.text_width(&s);
            let (x, y) = (cx - (tw / 2.0).floor(), mid - 2.0 * step + i as f32 * step);
            g.text(cv, &s, x, y, self.color, false);
            if i == self.line {
                self.lines[i].draw_cursor(g, cv, x, y, self.color);
            }
        }
        let t = g.tr("gui.done");
        g.button(cv, &t, Self::done(g));
    }
}

/// 告示牌文字的颜色：(字, 发光时的描边)。AbstractSignRenderer.getDarkColor。
/// canvas：帆布告示牌不发光的字按 0.6 调暗（原版 0.4）。
pub fn text_color(s: &sim::level::Sign, side: usize, canvas: bool) -> (u32, Option<u32>) {
    const TEXT: [u32; 16] = [
        16777215, 16738335, 16711935, 10141901, 16776960, 12582656, 16738740, 8421504, 13882323, 65535, 10494192, 255, 9127187, 65280, 16711680, 0,
    ];
    let c = TEXT[s.color[side] as usize & 15];
    let dim = |f: f64| [16, 8, 0].iter().fold(0xFF00_0000, |a, k| a | (((c >> k & 255) as f64 * f) as u32) << k);
    let dark = dim(0.4);
    if !s.glow[side] {
        (if canvas { dim(0.6) } else { dark }, None)
    } else {
        (0xFF00_0000 | c, Some(if c == 0 { 0xFFF0_EBCC } else { dark }))
    }
}
