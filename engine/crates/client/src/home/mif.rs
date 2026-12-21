//! 机器接口的界面（MachineInterfaceScreen）：一行一条设置（删、输出颜色、检测、选项），最多显示 6 行，上下按钮翻；
//! 下面“增加条件”、控制信号输入颜色。没贴着机器就只显示一句提示。设置在界面里留一份，改了就发（MessageBlockEntitySync）。

use glam::IVec3;
use sim::level::Level;
use sim::tech::ie::DYES;
use sim::tech::mif::{Check, Config, checks, configs};

use super::{Do, inside};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::tooltip;
use crate::guns::ui::{In, Out};

const DYE_RGB: [u32; 16] = [0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97, 0x169C9C, 0x8932B8, 0x3C44AA, 0x835432, 0x5E7C16, 0xB02E26, 0x1D1D21];
const WHITE: u32 = 0xFFFF_FFFF;
const GRAY: u32 = 0xFFAA_AAAA;
const HL: u32 = 0xFFF7_7F34;
const Y_SIZE: f32 = 186.0;
const MAX_SCROLL: usize = 6;
const ROW_H: f32 = 24.0;

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Delete(usize),
    Color(usize),
    CheckBox(usize),
    OptionBox(usize),
    Add,
    Input,
    Up,
    Down,
}

pub struct MifGui {
    pub pos: IVec3,
    /// 打开时贴着的机器（MACHINES 下标 + 1；0 = 没有）。
    code: i32,
    rows: Vec<Config>,
    /// 每行两个下拉框开着没有。
    open: Vec<[bool; 2]>,
    scroll: usize,
    input: usize,
    /// 最长的检测名、选项名（画的时候量）。
    lc: f32,
    lo: f32,
}

fn check_name(g: &Gui, c: Check) -> String {
    g.tr(&format!("gui.immersiveengineering.config.machine_interface.check.{}", c.key()))
}

fn option_name(g: &Gui, o: &str) -> String {
    g.tr(&format!("gui.immersiveengineering.config.machine_interface.option.{o}"))
}

impl MifGui {
    pub fn new(pos: IVec3, lv: &Level) -> Self {
        let t = lv.entities.get(&pos).and_then(|b| b.tech.as_ref());
        let code = t.map_or(0, |t| t.v[4]);
        let rows = t.map_or_else(Vec::new, |t| configs(&t.ext));
        let input = t.map_or(0, |t| t.v[2].clamp(0, 15) as usize);
        Self { pos, code, open: vec![[false; 2]; rows.len()], rows, scroll: 0, input, lc: 0.0, lo: 0.0 }
    }

    /// 刚放下、还没走过一刻时 v[4] 还是 0：等它认出机器（init 时机器已在）。
    pub fn frame(&mut self, lv: &Level) {
        if self.code == 0 {
            self.code = lv.entities.get(&self.pos).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.v[4]);
        }
    }

    pub fn fits(id: world::BlockId) -> bool {
        sim::tech::mif::is_mif(id)
    }

    fn list(&self) -> &'static [Check] {
        checks(self.code)
    }

    fn connected(&self) -> bool {
        !self.list().is_empty()
    }

    /// 一行各控件的宽：删 16、颜色 16、检测框、选项框（GuiSelectBox：20 + 最长的字），中间隔 4。
    fn widths(&self) -> [f32; 4] {
        [16.0, 16.0, 20.0 + self.lc, 20.0 + self.lo]
    }

    /// xSize = 23 + 16 × 中段数 + 41（中段数 = ceil((行宽 - 28) / 16)）。
    fn x_size(&self) -> f32 {
        if !self.connected() {
            return 144.0;
        }
        let [a, b, c, d] = self.widths();
        let row = a + 4.0 + b + 4.0 + c + 4.0 + d;
        23.0 + 16.0 * ((row - 28.0) / 16.0).ceil() + 41.0
    }

    fn origin(&self, g: &Gui) -> [f32; 2] {
        [((g.size.0 - self.x_size()) / 2.0).floor(), ((g.size.1 - Y_SIZE) / 2.0).floor()]
    }

    fn open_h(&self, i: usize, which: usize) -> f32 {
        let n = if which == 0 { self.list().len() } else { self.cfg_check(i).map_or(0, |c| c.options().len()) };
        9.0 * n as f32
    }

    fn cfg_check(&self, i: usize) -> Option<Check> {
        self.list().get(self.rows.get(i)?.check).copied()
    }

    /// 各控件的位置（相对屏幕）。下拉框开着时高 16 + 9 × 选项数。
    fn parts(&self, g: &Gui) -> Vec<(Hit, [f32; 4])> {
        let [l, t] = self.origin(g);
        let mut v = Vec::new();
        if !self.connected() {
            return v;
        }
        let [_, _, wc, wo] = self.widths();
        for i in self.scroll..self.rows.len().min(self.scroll + MAX_SCROLL) {
            let y = t + 10.0 + (i - self.scroll) as f32 * ROW_H;
            let x = l + 10.0;
            v.push((Hit::Delete(i), [x, y, 16.0, 16.0]));
            v.push((Hit::Color(i), [x + 20.0, y, 16.0, 16.0]));
            let hc = if self.open[i][0] { 16.0 + self.open_h(i, 0) } else { 16.0 };
            v.push((Hit::CheckBox(i), [x + 40.0, y, wc, hc]));
            let ho = if self.open[i][1] { 16.0 + self.open_h(i, 1) } else { 16.0 };
            v.push((Hit::OptionBox(i), [x + 44.0 + wc, y, wo, ho]));
        }
        let w = self.x_size();
        v.push((Hit::Add, [l + 6.0, t + 162.0, 72.0, 18.0]));
        v.push((Hit::Input, [l + w - 40.0, t + 163.0, 16.0, 16.0]));
        v.push((Hit::Up, [l + w - 20.0, t + 12.0, 16.0, 12.0]));
        v.push((Hit::Down, [l + w - 20.0, t + 147.0, 16.0, 12.0]));
        v
    }

    /// Screen.mouseClicked：按加进去的顺序找第一个点中的。
    fn hit(&self, g: &Gui) -> Option<(Hit, [f32; 4])> {
        let at = [g.mouse.0, g.mouse.1];
        self.parts(g).into_iter().find(|(_, r)| inside(*r, at))
    }

    fn send(&mut self, i: usize, c: Option<Config>, out: &mut Vec<Out>) {
        if let Some(c) = c {
            self.rows[i] = c;
        }
        out.push(Out::Home(Do::IeMif(self.pos, i, c.map(|c| c.pack()))));
    }

    pub fn input(&mut self, g: &Gui, e: In, out: &mut Vec<Out>) {
        let In::Down(0, _) = e else { return };
        let Some((h, [x, y, w, _])) = self.hit(g) else { return };
        let (mx, my) = g.mouse;
        out.push(Out::Sound("ui.button.click"));
        match h {
            Hit::Delete(i) => {
                // removeConfigurationRow
                self.rows.remove(i);
                self.open.remove(i);
                out.push(Out::Home(Do::IeMif(self.pos, i, None)));
            }
            Hit::Color(i) => {
                let mut c = self.rows[i];
                c.color = (c.color + 1) % 16;
                self.send(i, Some(c), out);
            }
            Hit::CheckBox(i) | Hit::OptionBox(i) => {
                let which = matches!(h, Hit::OptionBox(_)) as usize;
                if !self.open[i][which] {
                    self.open[i][which] = true;
                    return;
                }
                self.open[i][which] = false;
                // getHighlightedIndex
                let n = if which == 0 { self.list().len() } else { self.cfg_check(i).map_or(0, |c| c.options().len()) };
                let k = ((my - y - 8.0) / 9.0) as i32;
                if mx > x + (w - 10.0) || my - y - 8.0 < 0.0 || k as usize >= n {
                    return;
                }
                let mut c = self.rows[i];
                if which == 0 {
                    c.check = k as usize;
                    c.option = 0;
                } else {
                    c.option = k as usize;
                }
                self.send(i, Some(c), out);
            }
            Hit::Add => {
                let c = Config { check: 0, option: 0, color: 0 };
                let i = self.rows.len();
                self.rows.push(c);
                self.open.push([false; 2]);
                self.send(i, Some(c), out);
                // scrollTo
                while i >= self.scroll + MAX_SCROLL && self.scroll + 1 < self.rows.len() {
                    self.scroll += 1;
                }
            }
            Hit::Input => {
                self.input = (self.input + 1) % 16;
                out.push(Out::Home(Do::IeMifInput(self.pos, self.input)));
            }
            Hit::Up => self.scroll = self.scroll.saturating_sub(1),
            Hit::Down => {
                if self.scroll + 1 < self.rows.len() {
                    self.scroll += 1;
                }
            }
        }
    }

    fn select_box(&self, g: &mut Gui, cv: &mut Canvas, [x, y, w, _]: [f32; 4], open: bool, items: &[String], sel: usize) {
        let (mx, my) = g.mouse;
        let h = if open { 16.0 + 9.0 * items.len() as f32 } else { 16.0 };
        let over = mx >= x && my >= y && mx < x + w && my < y + h;
        if let Some(r) = g.tex("ie/gui/sprites/machine_interface/select_button") {
            cv.blit(r, x + w - 10.0, y, 10.0, 16.0);
        }
        let bh = if open { 9.0 * items.len() as f32 + 10.0 } else { 16.0 };
        if let Some(r) = g.tex("ie/gui/sprites/machine_interface/select_box") {
            cv.nine_slice(r, x, y, w - 10.0, bh, [5.0; 4], WHITE, false);
        }
        if open {
            let k = if mx > x + (w - 10.0) || my - y - 8.0 < 0.0 { -1 } else { ((my - y - 8.0) / 9.0) as i32 };
            for (j, s) in items.iter().enumerate() {
                let hl = over && k == j as i32;
                g.text(cv, s, x + 4.0, y + 8.0 + j as f32 * 9.0, if hl { HL } else { 0xFF55_5555 }, false);
            }
        } else if let Some(s) = items.get(sel) {
            g.text(cv, s, x + 4.0, y + 4.0, if over { HL } else { 0xFF55_5555 }, false);
        }
    }

    fn dye_button(g: &mut Gui, cv: &mut Canvas, [x, y, w, h]: [f32; 4], c: usize) {
        if let Some(r) = g.tex("ie/gui/sprites/machine_interface/color_button") {
            cv.blit(r, x, y, w, h);
        }
        cv.fill(x + 2.0, y + 2.0, x + w - 2.0, y + h - 2.0, 0xFF00_0000 | DYE_RGB[c]);
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let list = self.list();
        let names: Vec<String> = list.iter().map(|&c| check_name(g, c)).collect();
        let opts: Vec<String> = list.iter().flat_map(|c| c.options().iter()).map(|o| option_name(g, o)).collect();
        self.lc = names.iter().map(|s| g.text_width(s)).fold(0.0f32, f32::max);
        self.lo = opts.iter().map(|s| g.text_width(s)).fold(0.0f32, f32::max);
        let [l, t] = self.origin(g);
        let Some(bg) = g.tex("ie/gui/machine_interface") else { return };
        if !self.connected() {
            cv.blit_sub(bg, l, t + (Y_SIZE - 74.0) / 2.0, 144.0, 106.0, 112.0, 80.0, 144.0, 106.0, WHITE);
            let s = g.tr("gui.immersiveengineering.config.machine_interface.not_connected");
            let lines: Vec<String> = s.split('\n').flat_map(|p| g.wrap(p, 122.0)).collect();
            for (i, line) in lines.iter().enumerate() {
                g.text(cv, line, l + 12.0, t + (Y_SIZE - 74.0) / 2.0 + 14.0 + i as f32 * 9.0, 0xFF55_5555, false);
            }
            return;
        }
        let w = self.x_size();
        let mid = ((w - 64.0) / 16.0).round() as usize;
        cv.blit_sub(bg, l, t, 23.0, Y_SIZE, 0.0, 0.0, 23.0, Y_SIZE, WHITE);
        for i in 0..mid {
            cv.blit_sub(bg, l + 23.0 + 16.0 * i as f32, t, 16.0, Y_SIZE, 25.0, 0.0, 16.0, Y_SIZE, WHITE);
        }
        cv.blit_sub(bg, l + 23.0 + 16.0 * mid as f32, t, 41.0, Y_SIZE, 43.0, 0.0, 41.0, Y_SIZE, WHITE);
        let hover = self.hit(g).map(|h| h.0);
        let checks_txt: Vec<String> = list.iter().map(|&c| check_name(g, c)).collect();
        // 开着的下拉框（z + 2）最后画
        let mut later = Vec::new();
        for (h, r) in self.parts(g) {
            let on = hover == Some(h);
            match h {
                Hit::Delete(_) => {
                    let n = if on { "delete_hovered" } else { "delete" };
                    if let Some(s) = g.tex(&format!("ie/gui/sprites/machine_interface/{n}")) {
                        cv.blit(s, r[0], r[1], r[2], r[3]);
                    }
                }
                Hit::Color(i) => Self::dye_button(g, cv, r, self.rows[i].color),
                Hit::CheckBox(i) | Hit::OptionBox(i) => {
                    let which = matches!(h, Hit::OptionBox(_)) as usize;
                    if self.open[i][which] {
                        later.push((h, r));
                    } else {
                        self.draw_box(g, cv, h, r, &checks_txt);
                    }
                }
                Hit::Add => {
                    if let Some(s) = g.tex("ie/gui/sprites/machine_interface/add_button") {
                        cv.blit(s, r[0], r[1], r[2], r[3]);
                    }
                    let s = g.tr("gui.immersiveengineering.config.machine_interface.add");
                    let tw = g.text_width(&s);
                    g.text(cv, &s, r[0] + (r[2] / 2.0).floor() - (tw / 2.0).floor(), r[1] + ((r[3] - 8.0) / 2.0).floor(), if on { HL } else { 0xFFE0_E0E0 }, true);
                }
                Hit::Input => Self::dye_button(g, cv, r, self.input),
                Hit::Up | Hit::Down => {
                    let n = if h == Hit::Up { "up" } else { "down" };
                    let n = if on { format!("{n}_hovered") } else { n.to_string() };
                    if let Some(s) = g.tex(&format!("ie/gui/sprites/machine_interface/{n}")) {
                        cv.blit(s, r[0], r[1], r[2], r[3]);
                    }
                }
            }
        }
        for (h, r) in later {
            self.draw_box(g, cv, h, r, &checks_txt);
        }
        let s = g.tr("gui.immersiveengineering.config.machine_interface.input_color");
        let tw = g.text_width(&s);
        g.text(cv, &s, l + w - 48.0 - tw, t + 167.0, 0xFFE0_E0E0, false);
        // 提示：删除按钮、颜色按钮
        let (mx, my) = g.mouse;
        let tip = match hover {
            Some(Hit::Delete(_)) => vec![(g.tr("gui.immersiveengineering.config.machine_interface.remove"), WHITE)],
            Some(Hit::Color(i)) => self.color_tip(g, self.rows[i].color),
            Some(Hit::Input) => self.color_tip(g, self.input),
            _ => Vec::new(),
        };
        if !tip.is_empty() {
            tooltip(g, cv, &tip, mx, my, true);
        }
    }

    fn color_tip(&self, g: &Gui, c: usize) -> Vec<(String, u32)> {
        vec![(g.tr("gui.immersiveengineering.config.item_batcher.redstone_color"), WHITE), (g.tr(&format!("color.minecraft.{}", DYES[c])), GRAY)]
    }

    fn draw_box(&self, g: &mut Gui, cv: &mut Canvas, h: Hit, r: [f32; 4], checks_txt: &[String]) {
        match h {
            Hit::CheckBox(i) => self.select_box(g, cv, r, self.open[i][0], checks_txt, self.rows[i].check),
            Hit::OptionBox(i) => {
                let opts: Vec<String> = self.cfg_check(i).map_or(&[][..], |c| c.options()).iter().map(|o| option_name(g, o)).collect();
                self.select_box(g, cv, r, self.open[i][1], &opts, self.rows[i].option);
            }
            _ => {}
        }
    }
}
