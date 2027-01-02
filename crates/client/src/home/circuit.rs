//! 电路台界面（CircuitTableScreen）：运算列表（GuiSelectingList）、输入 / 输出寄存器按钮（GuiButtonLogicCircuitRegister）、
//! 名字框、电量条、各料要几个。选好的指令发给方块（CircuitTableMenu.receiveMessageFromScreen），产物格由 sim 算。

use sim::tech::logic::{Instr, OPS, REGISTERS, TABLE_ENERGY, instr_of};
use sim::item::Stack;

use super::inside;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::Edit;
use crate::gui::screen::tooltip;

const DYES: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];
/// DyeColor.getTextureDiffuseColor。
const DYE_RGB: [u32; 16] = [0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97, 0x169C9C, 0x8932B8, 0x3C44AA, 0x835432, 0x5E7C16, 0xB02E26, 0x1D1D21];
const WHITE: u32 = 0xFFFF_FFFF;
const GRAY: u32 = 0xFFAA_AAAA;
/// GuiSelectingList(58, 16, 36, 56)，padding 上 1 下 1 左 2：一页 6 行。
const LIST: [f32; 4] = [58.0, 16.0, 36.0, 56.0];
const PER_PAGE: usize = 6;
const OUT_BTN: [f32; 2] = [121.0, 56.0];
const NAME: [f32; 4] = [172.0, 10.0, 54.0, 12.0];
const COPY: [f32; 4] = [52.0, 7.0, 100.0, 70.0];
const ENERGY: [f32; 4] = [217.0, 26.0, 7.0, 46.0];

/// 寄存器的说明（LogicCircuitRegister.getDescription）：颜色 = “█ 颜色名”（方块染那个颜色），R0..R7 = “寄存器 n”。
pub fn register_text(g: &Gui, r: usize) -> String {
    if r < 16 {
        // Lib.getRedstoneColorComponent：黑色换成 0x2D2C38 才看得见
        let c = if r == 15 { 0x2D2C38 } else { DYE_RGB[r] };
        format!("§#{c:06X}\u{2588} §r{}", g.tr(&format!("color.minecraft.{}", DYES[r])))
    } else {
        g.fill("desc.immersiveengineering.info.register", &[&(r - 16).to_string()])
    }
}

/// LogicCircuitInstruction.getFormattedString：输出 = 运算: 输入, 输入（中间灰色）。
pub fn instr_text(g: &Gui, i: &Instr) -> String {
    let mut s = format!("{}§7 = {}", register_text(g, i.out as usize), g.tr(&format!("desc.immersiveengineering.info.operator.{}", OPS[i.op as usize].0.to_lowercase())));
    for (k, &r) in i.ins.iter().enumerate() {
        s += if k == 0 { "§7: " } else { "§7, " };
        s += &register_text(g, r as usize);
    }
    s
}

pub struct Circuit {
    /// 列表选的运算、滚到第几行。
    sel: Option<usize>,
    off: usize,
    ins: [usize; 2],
    out: usize,
    pub name: Edit,
    pub naming: bool,
    /// 第 3 格放着的电路板上的指令（改写）。
    edit: Option<Instr>,
    edit_title: sim::item::Name,
    counts: [i32; 3],
    energy: i64,
    /// 上回发给方块的。
    sent: Option<(Option<Instr>, String)>,
    /// 列表里鼠标停着的那行、停了多久（字太长时滚动）。
    hover: Option<usize>,
    hover_t: u32,
}

impl Circuit {
    pub fn new() -> Self {
        Self { sel: None, off: 0, ins: [0; 2], out: 0, name: Edit::new("", 50), naming: false, edit: None, edit_title: Default::default(), counts: [0; 3], energy: 0, sent: None, hover: None, hover_t: 0 }
    }

    fn op(&self) -> Option<usize> {
        self.edit.as_ref().map(|i| i.op as usize).or(self.sel)
    }

    /// 现在拼出来的指令（输入不够就没有）。
    fn instr(&self) -> Option<Instr> {
        let op = self.op()?;
        Instr::new(op, self.out, &self.ins[..OPS[op].1])
    }

    fn inputs(&self) -> Vec<[f32; 2]> {
        let Some(op) = self.op() else { return Vec::new() };
        let n = OPS[op].1;
        let start = 130.0 - (n as f32 * 10.0 - 1.0);
        (0..n).map(|i| [start + 20.0 * i as f32, 18.0]).collect()
    }

    /// 每帧：方块那边的料、电、改写格。
    pub fn sync(&mut self, items: &[Option<Stack>], energy: i64) {
        self.energy = energy;
        for k in 0..3 {
            self.counts[k] = items.get(k).cloned().flatten().map_or(0, |s| s.count as i32);
        }
        let e = items.get(3).cloned().flatten();
        let now = e.as_ref().and_then(instr_of).cloned();
        if now != self.edit {
            // slotClicked → updateButtons：改写时按板上的设好按钮、名字填上板的名字
            if let Some(i) = &now {
                self.sel = Some(i.op as usize);
                self.ins = [0; 2];
                for (k, &r) in i.ins.iter().enumerate() {
                    self.ins[k] = r as usize;
                }
                self.out = i.out as usize;
                let t = e.map_or_else(Default::default, |s| s.title().clone());
                if !t.is_empty() && t != self.edit_title {
                    self.name = Edit::new(t.as_str(), 50);
                }
                self.edit_title = t;
            }
            self.edit = now;
        }
    }

    /// updateInstruction：变了才发。
    fn send(&mut self, pos: glam::IVec3, out: &mut Vec<super::Do>) {
        let now = (self.instr(), self.name.text());
        if self.sent.as_ref() != Some(&now) {
            out.push(super::Do::IeCircuit(pos, now.0.clone(), now.1.clone()));
            self.sent = Some(now);
        }
    }

    /// 点界面（相对左上角）。carried = 手上拿的东西。返回 true = 点到控件。
    pub fn click(&mut self, pos: glam::IVec3, x: f32, y: f32, carried: Option<Stack>, out: &mut Vec<super::Do>) -> bool {
        let at = [x, y];
        // 名字改了（EditBox 的 responder）先发
        self.send(pos, out);
        let hit_name = inside(NAME, at);
        if hit_name && !self.naming {
            self.name.focus();
        }
        self.naming = hit_name;
        if hit_name {
            return true;
        }
        // 拿着电路板点中间那块：照板上的设好（原版不发，等下次改按钮才发）
        if inside(COPY, at)
            && let Some(i) = carried.as_ref().and_then(instr_of)
        {
            self.sel = Some(i.op as usize);
            self.ins = [0; 2];
            self.out = i.out as usize;
            for (k, &r) in i.ins.iter().enumerate() {
                self.ins[k] = r as usize;
            }
            return true;
        }
        if self.edit.is_none() && inside(LIST, at) {
            let row = ((y - LIST[1]) / 9.0) as usize;
            if row < PER_PAGE.min(OPS.len()) {
                let s = self.off + row;
                if self.sel != Some(s) {
                    // updateButtons：输入按钮重建（从白色开始）
                    self.ins = [0; 2];
                }
                self.sel = Some(s);
                self.send(pos, out);
            }
            return true;
        }
        if let Some(i) = self.inputs().iter().position(|&[bx, by]| inside([bx, by, 18.0, 18.0], at)) {
            self.ins[i] = (self.ins[i] + 1) % REGISTERS;
            self.send(pos, out);
            return true;
        }
        if inside([OUT_BTN[0], OUT_BTN[1], 18.0, 18.0], at) {
            self.out = (self.out + 1) % REGISTERS;
            self.send(pos, out);
            return true;
        }
        false
    }

    /// 关界面前把名字发掉。
    pub fn flush(&mut self, pos: glam::IVec3, out: &mut Vec<super::Do>) {
        self.send(pos, out);
    }

    pub fn wheel(&mut self, mouse: [f32; 2], dy: f32) -> bool {
        if !inside(LIST, mouse) {
            return false;
        }
        let max = OPS.len() - PER_PAGE;
        if dy < 0.0 && self.off < max {
            self.off += 1;
        }
        if dy > 0.0 && self.off > 0 {
            self.off -= 1;
        }
        true
    }

    /// 打字：鼠标停在寄存器按钮上时，数字 0..7 = R0..R7（原版 +15，落在 15..22），字母 = 按颜色名首字母轮着换。
    pub fn char_typed(&mut self, g: &Gui, mouse: [f32; 2], c: char, pos: glam::IVec3, out: &mut Vec<super::Do>) -> bool {
        let slot: Option<&mut usize> = if let Some(i) = self.inputs().iter().position(|&[bx, by]| inside([bx, by, 18.0, 18.0], mouse)) {
            Some(&mut self.ins[i])
        } else if inside([OUT_BTN[0], OUT_BTN[1], 18.0, 18.0], mouse) {
            Some(&mut self.out)
        } else {
            None
        };
        let Some(r) = slot else { return false };
        let c = c.to_lowercase().next().unwrap_or(c);
        if let Some(n) = c.to_digit(10).filter(|&n| n < 8) {
            *r = n as usize + 15;
        } else if c.is_alphabetic() {
            let opts: Vec<usize> = (0..16).filter(|&d| g.tr(&format!("color.minecraft.{}", DYES[d])).to_lowercase().starts_with(c)).collect();
            if opts.is_empty() {
                return false;
            }
            let at = opts.iter().position(|&o| o == *r);
            let next = at.map_or(0, |k| (k + 1) % opts.len());
            *r = (opts[next] + REGISTERS - 1) % REGISTERS;
        } else {
            return false;
        }
        self.send(pos, out);
        true
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, mouse: [f32; 2]) {
        // EnergyInfoArea
        let [ex, ey, ew, eh] = ENERGY;
        let stored = (eh * (self.energy as f32 / TABLE_ENERGY as f32)) as i32 as f32;
        cv.gradient(l + ex, t + ey + eh - stored, l + ex + ew, t + ey + eh, 0xFFB5_1500, 0xFF60_0B00);
        self.draw_list(g, cv, l, t, mouse);
        // 寄存器按钮
        let tex = g.tex("ie/gui/sprites/circuit_table/register_button");
        let mut btns: Vec<([f32; 2], usize)> = self.inputs().into_iter().zip(self.ins).collect();
        btns.push((OUT_BTN, self.out));
        for ([x, y], r) in btns {
            if let Some(b) = tex {
                cv.blit(b, l + x, t + y, 18.0, 18.0);
            }
            if r < 16 {
                cv.fill(l + x + 3.0, t + y + 3.0, l + x + 15.0, t + y + 15.0, 0xFF00_0000 | DYE_RGB[r]);
            } else {
                let hov = inside([x, y, 18.0, 18.0], mouse);
                g.text(cv, &format!("R{}", r - 16), l + x + 3.0, t + y + 5.0, if hov { 0xFFF7_7F34 } else { 0xFFE0_E0E0 }, false);
            }
        }
        // 名字框（不带边框，白字）
        let s = self.name.text();
        g.text(cv, &s, l + NAME[0], t + NAME[1], WHITE, true);
        if self.naming {
            self.name.draw_cursor(g, cv, l + NAME[0], t + NAME[1], WHITE);
        }
        // renderLabels
        const LIGHT_GRAY: u32 = 0xFFD3_D3D3;
        for (k, x, y) in [("operator", 76.0, 4.0), ("inputs", 130.0, 8.0), ("outputs", 130.0, 42.0)] {
            let s = g.tr(&format!("gui.immersiveengineering.config.circuit_table.{k}"));
            let w = (g.text_width(&s) / 2.0).floor();
            g.text(cv, &s, l + x - w, t + y, LIGHT_GRAY, true);
        }
        let need = self.instr().filter(|_| self.edit.is_none());
        for k in 0..3 {
            let (n, c) = match &need {
                Some(i) => {
                    let n = i.cost(k);
                    (n, if self.counts[k] >= n { 0xFF00_FF00 } else { 0xFFFF_0000 })
                }
                None => (0, LIGHT_GRAY),
            };
            g.text(cv, &format!("x {n}"), l + 30.0, t + 18.0 + 20.0 * k as f32, c, true);
        }
    }

    /// GuiReactiveList.renderWidget + GuiSelectingList 的选中底色。
    fn draw_list(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, mouse: [f32; 2]) {
        let [x, y, w, h] = LIST;
        let (x, y) = (l + x, t + y);
        let max = OPS.len() - PER_PAGE;
        // 滑条
        let sp = |n: &str| format!("ie/gui/sprites/slider_vertical/{n}");
        if let Some(r) = g.tex(&sp("top")) {
            cv.blit(r, x + w - 6.0, y, 6.0, 4.0);
        }
        if let Some(r) = g.tex(&sp("bottom")) {
            cv.blit(r, x + w - 6.0, y + h - 4.0, 6.0, 4.0);
        }
        if let Some(r) = g.tex(&sp("center")) {
            let mut i = 0.0;
            while i < h - 8.0 {
                cv.blit(r, x + w - 6.0, y + 4.0 + i, 6.0, 2.0);
                i += 2.0;
            }
        }
        let size = (h - max as f32 * 9.0).max(6.0);
        let shift = (h - size) / max as f32 * self.off as f32;
        if let Some(r) = g.tex(&sp("button_top")) {
            cv.blit(r, x + w - 5.0, (y + shift + 1.0).floor(), 4.0, 2.0);
        }
        if let Some(r) = g.tex(&sp("button_bottom")) {
            cv.blit(r, x + w - 5.0, (y + shift + size - 4.0).floor(), 4.0, 3.0);
        }
        if let Some(r) = g.tex(&sp("button_center")) {
            for i in 0..(size - 7.0).max(0.0) as i32 {
                cv.blit(r, x + w - 5.0, (y + shift + 3.0 + i as f32).floor(), 4.0, 1.0);
            }
        }
        let active = self.edit.is_none();
        let hovered = active && inside(LIST, mouse);
        let str_w = w - 2.0 - 6.0;
        let mut target = None;
        for i in 0..PER_PAGE {
            let j = self.off + i;
            let my = mouse[1] - LIST[1];
            let over = hovered && my >= i as f32 * 9.0 && my < (i + 1) as f32 * 9.0;
            if over {
                target = Some(j);
                if self.hover == Some(j) {
                    self.hover_t += 1;
                } else {
                    (self.hover, self.hover_t) = (Some(j), 0);
                }
            }
            let mut s = OPS[j].0.to_string();
            if g.text_width(&s) > str_w {
                if over && self.hover_t > 20 {
                    let k = self.hover_t as usize / 10 % s.len();
                    s = format!("{} {}", &s[k..], &s[..k]);
                }
                while !s.is_empty() && g.text_width(&s) > str_w {
                    s.pop();
                }
            }
            g.text(cv, &s, x + 2.0, y + 1.0 + 9.0 * i as f32, if over { 0xFFF7_7F34 } else { 0xFFE0_E0E0 }, true);
        }
        if target.is_none() {
            (self.hover, self.hover_t) = (None, 0);
        }
        if let Some(s) = self.op().filter(|&s| s >= self.off && s - self.off < PER_PAGE) {
            let yo = (s - self.off) as f32 * 9.0;
            cv.fill(x, y + yo, x + w, y + yo + 9.0, 0x88F7_7F34);
        }
    }

    /// 提示：寄存器按钮、电量、拿着电路板时的“复制”、空格子是放什么的。返回 true = 画了。
    pub fn tooltip(&self, g: &mut Gui, cv: &mut Canvas, at: [f32; 2], (mx, my): (f32, f32), carried: Option<Stack>, empty_slot: Option<usize>) -> bool {
        let mut v: Vec<(String, u32)> = Vec::new();
        let mut btns: Vec<([f32; 2], usize)> = self.inputs().into_iter().zip(self.ins).collect();
        btns.push((OUT_BTN, self.out));
        if let Some((_, r)) = btns.iter().find(|([x, y], _)| inside([*x, *y, 18.0, 18.0], at)) {
            v.push((register_text(g, *r), WHITE));
        }
        if inside(ENERGY, at) {
            v.push((format!("{}/{} IF", self.energy, TABLE_ENERGY), WHITE));
        }
        if inside(COPY, at) && carried.as_ref().and_then(instr_of).is_some() {
            v.push((g.tr("desc.immersiveengineering.info.circuit_table.copy"), GRAY));
        }
        if let Some(k) = empty_slot {
            let n = ["backplane", "logic", "solder", "edit"].get(k);
            if let Some(n) = n {
                v.push((g.tr(&format!("desc.immersiveengineering.info.circuit_table.slot.{n}")), GRAY));
            }
        }
        if v.is_empty() {
            return false;
        }
        tooltip(g, cv, &v, mx, my, true);
        true
    }
}
