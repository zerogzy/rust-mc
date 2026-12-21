//! 沉浸工程用螺丝刀开的设置界面：红石接线器（RedstoneConnectorScreen）、红石探针（RedstoneProbeScreen）、
//! 红石状态单元（RedstoneStateCellScreen）、红石计时器（RedstoneTimerScreen）、警报器（SirenScreen）、红石配线盘（RedstoneSwitchboardScreen）。
//! 都是 ClientBlockEntityScreen：没有底图，只有按钮；点了就把新的方块状态发回去（MessageBlockEntitySync → ie_configure_rs）。

use glam::IVec3;
use sim::level::Level;
use sim::tech::ie::{DYES, board_setting, has_config, rs_rx, rs_tx, timer_setting};
use sim::tech::{Rs, Tk, tk};
use world::BlockId;
use world::blocks::reg;

use super::{Do, inside};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::tooltip;
use crate::guns::ui::{In, Out};

/// DyeColor.getTextColor。
const DYE_TEXT: [u32; 16] = [0xFFFFFF, 0xFF681F, 0xFF00FF, 0x9AC0CD, 0xFFFF00, 0xBFFF00, 0xFF69B4, 0x808080, 0xD3D3D3, 0x00FFFF, 0xA020F0, 0x0000FF, 0x8B4513, 0x00FF00, 0xFF0000, 0x000000];
const GRAY: u32 = 0xFFAA_AAAA;
const WHITE: u32 = 0xFFFF_FFFF;

pub struct RsConfig {
    pub pos: IVec3,
    id: BlockId,
    kind: Rs,
    /// 方块实体的数（探针阈值、状态单元的置位 / 复位频道、计时器的设置）。
    v: [i32; 8],
    /// 正在拖滑条。
    drag: bool,
    /// 警报器的声音下拉框开着。
    open: bool,
    /// 配线盘：每个输出的反相按钮、手上拿着的输入线。
    invert: [bool; 16],
    plug: Option<usize>,
    /// 下拉框里最长的字有多宽（画的时候量）。
    sel_text: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Io,
    /// 第几组（0 = 接线器 / 探针发，1 = 探针收）、哪个颜色。
    Color(usize, usize),
    Slider,
    /// 计时器的“要控制信号”勾选框
    Check,
    /// 警报器的声音下拉框
    Select,
    /// 配线盘：输入插口、输出插口、反相按钮
    In(usize),
    Out(usize),
    Inv(usize),
}

/// DyeColor.getFireworkColor（配线盘的线）。
const FIREWORK: [u32; 16] = [0xF0F0F0, 0xEB8844, 0xC354CD, 0x6689D3, 0xDECF2A, 0x41CD34, 0xD88198, 0x434343, 0xABABAB, 0x287697, 0x7B2FBE, 0x253192, 0x51301A, 0x3B511A, 0xB3312C, 0x1E1B1B];
const SOUNDS: [&str; 3] = ["siren", "klaxon", "buzzer"];

impl RsConfig {
    pub fn new(pos: IVec3, id: BlockId, lv: &Level) -> Self {
        let kind = if let Tk::Rs(k) = tk(id) { k } else { Rs::Conn };
        let v = lv.entities.get(&pos).and_then(|b| b.tech.as_ref()).map_or([0; 8], |t| t.v);
        // init：settings 里各输出的反相
        let invert = std::array::from_fn(|o| board_setting(&v, o).is_some_and(|s| s.1));
        Self { pos, id, kind, v, drag: false, open: false, invert, plug: None, sel_text: 0.0 }
    }

    pub fn fits(id: BlockId) -> bool {
        has_config(id)
    }

    fn size(&self) -> (f32, f32) {
        match self.kind {
            Rs::Conn => (100.0, 120.0),
            Rs::Siren => (118.0, 120.0),
            Rs::Board => (240.0, 138.0),
            _ => (216.0, 80.0),
        }
    }

    /// ClientBlockEntityScreen.init：guiLeft = (width - xSize) / 2。
    fn origin(&self, g: &Gui) -> [f32; 2] {
        let (w, h) = self.size();
        [((g.size.0 - w) / 2.0).floor(), ((g.size.1 - h) / 2.0).floor()]
    }

    fn slider(&self, g: &Gui) -> [f32; 4] {
        let [l, t] = self.origin(g);
        [l + 15.0, t, if self.kind == Rs::Timer { 176.0 } else { 64.0 }, 8.0]
    }

    /// 滑条：(现在的值, 最小, 最大, 存在 v 的第几个)。
    fn slider_range(&self) -> (i32, i32, i32, usize) {
        if self.kind == Rs::Timer { (timer_setting(&self.v), 8, 200, 2) } else { (self.v[3], 0, 15, 3) }
    }

    /// 所有按钮和它们的框。
    fn parts(&self, g: &Gui) -> Vec<(Hit, [f32; 4])> {
        let [l, t] = self.origin(g);
        let mut v = Vec::new();
        let grid = |x: f32, y: f32, i: usize| [x + (i % 4) as f32 * 14.0, y + (i / 4) as f32 * 14.0, 12.0, 12.0];
        match self.kind {
            Rs::Probe | Rs::Timer => {
                for i in 0..16 {
                    v.push((Hit::Color(0, i), grid(l + 20.0, t + 28.0, i)));
                    v.push((Hit::Color(1, i), grid(l + 136.0, t + 28.0, i)));
                }
                if self.kind == Rs::Timer {
                    v.push((Hit::Check, [l + 106.0, t + 84.0, 8.0, 8.0]));
                }
                v.push((Hit::Slider, self.slider(g)));
            }
            Rs::Siren => {
                for i in 0..16 {
                    v.push((Hit::Color(0, i), grid(l + 4.0, t + 22.0, i)));
                }
                v.push((Hit::Select, self.select_box(g)));
            }
            Rs::Board => {
                for i in 0..16 {
                    let x = l + 9.0 + i as f32 * 14.0;
                    v.push((Hit::Inv(i), [x, t + 105.0, 12.0, 11.0]));
                    v.push((Hit::In(i), [x, t + 30.0, 12.0, 12.0]));
                    v.push((Hit::Out(i), [x, t + 86.0, 12.0, 12.0]));
                }
            }
            // 置位、复位、输出
            Rs::Cell => {
                for i in 0..16 {
                    v.push((Hit::Color(0, i), grid(l, t + 12.0, i)));
                    v.push((Hit::Color(1, i), grid(l + 120.0, t + 12.0, i)));
                    v.push((Hit::Color(2, i), grid(l + 60.0, t + 88.0, i)));
                }
            }
            _ => {
                v.push((Hit::Io, [l + 41.0, t + 20.0, 18.0, 18.0]));
                for i in 0..16 {
                    v.push((Hit::Color(0, i), grid(l + 22.0, t + 44.0, i)));
                }
            }
        }
        v
    }

    /// GuiSelectBox：宽 = max(20 + 50, 20 + 最长的字)；开着时高 16 + 9 × 3。
    fn select_box(&self, g: &Gui) -> [f32; 4] {
        let [l, t] = self.origin(g);
        [l + 64.0, t + 22.0, (20.0 + 50.0f32).max(20.0 + self.sel_text), if self.open { 16.0 + 27.0 } else { 16.0 }]
    }

    fn hit(&self, g: &Gui) -> Option<Hit> {
        let at = [g.mouse.0, g.mouse.1];
        self.parts(g).into_iter().find(|(_, r)| inside(*r, at)).map(|(h, _)| h)
    }

    /// 这组颜色存在哪：Ok(方块属性) 或 Err(v 的第几个)。
    fn color_slot(&self, set: usize) -> Result<&'static str, usize> {
        match (self.kind, set) {
            (Rs::Probe, 0) => Ok("tx"),
            (Rs::Probe, _) => Ok("rx"),
            (Rs::Cell, 0) => Err(2),
            (Rs::Cell, 1) => Err(3),
            (Rs::Timer, 1) => Err(7),
            (Rs::Siren, _) => Err(2),
            _ => Ok("channel"),
        }
    }

    /// 这个颜色按钮现在是不是选着的。
    fn chosen(&self, set: usize, i: usize) -> bool {
        match self.color_slot(set) {
            Ok("tx") => rs_tx(self.id) == i,
            Ok(_) => rs_rx(self.id) == i,
            Err(k) => self.v[k] == i as i32,
        }
    }

    fn output(&self) -> bool {
        reg().is(self.id, "io", "out")
    }

    pub fn frame(&mut self, lv: &Level, get: &dyn Fn(IVec3) -> BlockId) {
        let id = get(self.pos);
        if has_config(id) {
            self.id = id;
        }
        let now = lv.entities.get(&self.pos).and_then(|b| b.tech.as_ref()).map_or([0; 8], |t| t.v);
        let k = self.slider_range().3;
        let keep = self.v[k];
        self.v = now;
        if self.drag {
            self.v[k] = keep;
        }
    }

    /// ExtendedSlider.setValueFromMouse：按步长 1 取整。
    fn slide(&mut self, g: &Gui, out: &mut Vec<Out>) {
        let [x, _, w, _] = self.slider(g);
        let (cur, lo, hi, k) = self.slider_range();
        let v = ((g.mouse.0 - (x + 4.0)) / (w - 8.0)).clamp(0.0, 1.0);
        let n = lo + (v * (hi - lo) as f32).round() as i32;
        if n != cur {
            self.v[k] = n;
            out.push(Out::Home(Do::IeRs(self.pos, self.id, Some((k, n)))));
        }
    }

    /// 配线盘 addSetting（界面这边先改，再发给方块）。
    fn board_add(&mut self, out: &mut Vec<Out>, input: usize, o: usize) {
        for k in 0..16 {
            if board_setting(&self.v, k).is_some_and(|(i, _)| i == input) {
                set_local(&mut self.v, k, None);
            }
        }
        set_local(&mut self.v, o, Some((input, self.invert[o])));
        out.push(Out::Home(Do::IeBoard(self.pos, o, Some((input, self.invert[o])))));
    }

    pub fn input(&mut self, g: &Gui, e: In, out: &mut Vec<Out>) {
        // GuiSelectBox 开着时：点在列表上选那个，点哪都收起
        if self.open {
            if let In::Down(0, _) = e {
                let [x, y, w, _] = self.select_box(g);
                let (mx, my) = g.mouse;
                if inside(self.select_box(g), [mx, my]) {
                    out.push(Out::Sound("ui.button.click"));
                    let k = ((my - y - 8.0) / 9.0).floor();
                    if mx <= x + w - 10.0 && (0.0..3.0).contains(&k) {
                        self.v[3] = k as i32;
                        out.push(Out::Home(Do::IeRs(self.pos, self.id, Some((3, k as i32)))));
                    }
                }
                self.open = false;
                return;
            }
        }
        match e {
            In::Down(0, _) if self.kind == Rs::Board => {
                let h = self.hit(g);
                if h.is_some() {
                    out.push(Out::Sound("ui.button.click"));
                }
                match h {
                    Some(Hit::Inv(i)) => {
                        self.invert[i] = !self.invert[i];
                        if let Some((input, _)) = board_setting(&self.v, i) {
                            self.board_add(out, input, i);
                        }
                    }
                    Some(Hit::In(i)) => self.plug = Some(i),
                    Some(Hit::Out(i)) => {
                        if let Some(c) = self.plug.take() {
                            self.board_add(out, c, i);
                        } else {
                            // removeSetting(selectInput)：拔下来的线拿在手上
                            if let Some((input, _)) = board_setting(&self.v, i) {
                                self.plug = Some(input);
                            }
                            set_local(&mut self.v, i, None);
                            out.push(Out::Home(Do::IeBoard(self.pos, i, None)));
                        }
                    }
                    _ => self.plug = None,
                }
            }
            In::Down(0, _) => match self.hit(g) {
                Some(Hit::Io) => {
                    out.push(Out::Sound("ui.button.click"));
                    let next = reg().with(self.id, "io", if self.output() { "in" } else { "out" });
                    out.push(Out::Home(Do::IeRs(self.pos, next, None)));
                }
                // 选着的那个点不动（isValidClickButton：!getState()）
                Some(Hit::Color(set, i)) if !self.chosen(set, i) => {
                    out.push(Out::Sound("ui.button.click"));
                    let d = match self.color_slot(set) {
                        Ok(prop) => Do::IeRs(self.pos, reg().with(self.id, prop, DYES[i]), None),
                        Err(k) => Do::IeRs(self.pos, self.id, Some((k, i as i32))),
                    };
                    out.push(Out::Home(d));
                }
                Some(Hit::Select) => {
                    out.push(Out::Sound("ui.button.click"));
                    self.open = true;
                }
                Some(Hit::Check) => {
                    out.push(Out::Sound("ui.button.click"));
                    out.push(Out::Home(Do::IeRs(self.pos, self.id, Some((4, (self.v[4] == 0) as i32)))));
                }
                Some(Hit::Slider) => {
                    self.drag = true;
                    self.slide(g, out);
                }
                _ => {}
            },
            In::Move if self.drag => self.slide(g, out),
            In::Up(0) if self.drag => {
                self.drag = false;
                out.push(Out::Sound("ui.button.click"));
            }
            In::Key(winit::keyboard::KeyCode::KeyE, ..) => out.push(Out::Close),
            _ => {}
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        if self.kind == Rs::Board {
            return self.draw_board(g, cv);
        }
        if self.kind == Rs::Siren {
            self.sel_text = SOUNDS.iter().map(|s| { let s = g.tr(&format!("gui.immersiveengineering.config.siren.sound.{s}")); g.text_width(&s) }).fold(0.0f32, f32::max);
        }
        let [l, t] = self.origin(g);
        let hover = if self.open { None } else { self.hit(g) };
        for (h, [x, y, w, hh]) in self.parts(g) {
            let on = hover == Some(h);
            match h {
                Hit::Io => {
                    let s = if self.output() { "output" } else { "input" };
                    if let Some(r) = g.tex(&format!("ie/gui/sprites/redstone_configuration/{s}")) {
                        cv.blit(r, x, y, w, hh);
                    }
                }
                Hit::Color(set, i) => {
                    let st = self.chosen(set, i);
                    if let Some(r) = g.tex(&format!("ie/gui/sprites/redstone_configuration/color_{st}")) {
                        cv.blit(r, x, y, w, hh);
                    }
                    let c = DYE_TEXT[i];
                    let c = if st { c } else { (c >> 16 & 0xFF) / 4 << 16 | (c >> 8 & 0xFF) / 4 << 8 | (c & 0xFF) / 4 };
                    cv.fill(x + 3.0, y + 3.0, x + 9.0, y + 9.0, 0xFF00_0000 | c);
                }
                Hit::In(_) | Hit::Out(_) | Hit::Inv(_) => {}
                // GuiSelectBox.renderWidget：右边按钮 + 九宫格底 + 字（选中的高亮）
                Hit::Select => {
                    if let Some(r) = g.tex("ie/gui/sprites/machine_interface/select_button") {
                        cv.blit(r, x + w - 10.0, y, 10.0, 16.0);
                    }
                    let bh = if self.open { 27.0 + 10.0 } else { hh };
                    if let Some(r) = g.tex("ie/gui/sprites/machine_interface/select_box") {
                        cv.nine_slice(r, x, y, w - 10.0, bh, [5.0; 4], WHITE, false);
                    }
                    let (mx, my) = g.mouse;
                    let over = mx >= x && my >= y && mx < x + w && my < y + hh;
                    if self.open {
                        let k = ((my - y - 8.0) / 9.0).floor();
                        for (j, s) in SOUNDS.iter().enumerate() {
                            let hl = over && mx <= x + w - 10.0 && k == j as f32;
                            let s = g.tr(&format!("gui.immersiveengineering.config.siren.sound.{s}"));
                            g.text(cv, &s, x + 4.0, y + 8.0 + j as f32 * 9.0, if hl { 0xFFF7_7F34 } else { 0xFF55_5555 }, false);
                        }
                    } else {
                        let s = g.tr(&format!("gui.immersiveengineering.config.siren.sound.{}", SOUNDS[self.v[3].clamp(0, 2) as usize]));
                        g.text(cv, &s, x + 4.0, y + 4.0, if over { 0xFFF7_7F34 } else { 0xFF55_5555 }, false);
                    }
                }
                // GuiButtonCheckbox：底图 + 勾（✔ 居中、y - 2）+ 右边的字（textOffset = 宽 + 1, 高 / 2 - 3）
                Hit::Check => {
                    if let Some(r) = g.tex("ie/gui/sprites/hud/checkbox") {
                        cv.blit(r, x, y, w, hh);
                    }
                    let c = if on { 0xFFF7_7F34 } else { 0xFFE0_E0E0 };
                    if self.v[4] != 0 {
                        let cw = g.text_width("\u{2714}");
                        g.text(cv, "\u{2714}", x + (w / 2.0).floor() - (cw / 2.0).floor(), y - 2.0, c, true);
                    }
                    let s = g.tr("gui.immersiveengineering.config.redstone_require_control_signal");
                    g.text(cv, &s, x + w + 1.0, y + (hh / 2.0).floor() - 3.0, c, false);
                }
                Hit::Slider => {
                    // GuiSliderIE.renderWidget
                    for (n, dx, sw) in [("left", 0.0, 4.0), ("right", w - 4.0, 4.0)] {
                        if let Some(r) = g.tex(&format!("ie/gui/sprites/slider_horizontal/{n}")) {
                            cv.blit(r, x + dx, y, sw, hh);
                        }
                    }
                    if let Some(r) = g.tex("ie/gui/sprites/slider_horizontal/center") {
                        let mut i = 0.0;
                        while i < w - 8.0 {
                            cv.blit(r, x + 4.0 + i, y, 2.0, hh);
                            i += 2.0;
                        }
                    }
                    let (cur, lo, hi, _) = self.slider_range();
                    let v = (cur - lo) as f32 / (hi - lo) as f32;
                    if let Some(r) = g.tex("ie/gui/sprites/slider_horizontal/slider") {
                        cv.blit(r, x + 2.0 + (v * (w - 2.0)).floor() - 2.0, y, 4.0, 8.0);
                    }
                    let s = if self.kind == Rs::Timer { time_text(g, cur) } else { format!("{}{}", g.tr("gui.immersiveengineering.config.output_threshold"), cur) };
                    let c = if on || self.drag { 0xFFFF_FFA0 } else { 0xFFE0_E0E0 };
                    let tw = g.text_width(&s);
                    g.text(cv, &s, x + (w / 2.0).floor() - (tw / 2.0).floor(), y - 10.0 + hh / 2.0 - 3.0, c, true);
                }
            }
        }
        match self.kind {
            Rs::Probe | Rs::Timer => {
                let (a, b) = if self.kind == Rs::Probe { ("sending", "receiving") } else { ("output", "control") };
                let a = g.tr(&format!("gui.immersiveengineering.config.redstone_color_{a}"));
                g.text(cv, &a, l, t + 18.0, WHITE, true);
                let b = g.tr(&format!("gui.immersiveengineering.config.redstone_color_{b}"));
                g.text(cv, &b, l + 116.0, t + 18.0, WHITE, true);
            }
            Rs::Cell => {
                // drawCenteredString
                for (k, x, y) in [("set", 20.0, 0.0), ("reset", 156.0, 0.0), ("output", 88.0, 76.0)] {
                    let s = g.tr(&format!("gui.immersiveengineering.config.redstone_color_{k}"));
                    let w = g.text_width(&s);
                    g.text(cv, &s, l + x - (w / 2.0).floor(), t + y, WHITE, true);
                }
            }
            _ => {}
        }
        // drawGuiContainerForegroundLayer 的提示
        let (mx, my) = g.mouse;
        match hover {
            Some(Hit::Io) => {
                let v = vec![
                    (g.tr("gui.immersiveengineering.config.redstone_iomode"), WHITE),
                    (g.tr(&format!("desc.immersiveengineering.info.blockSide.io.{}", if self.output() { "output" } else { "input" })), GRAY),
                ];
                tooltip(g, cv, &v, mx, my, true);
            }
            Some(Hit::Color(_, i)) => {
                let v = vec![(g.tr("gui.immersiveengineering.config.redstone_color"), WHITE), (g.tr(&format!("color.minecraft.{}", DYES[i])), GRAY)];
                tooltip(g, cv, &v, mx, my, true);
            }
            _ => {}
        }
    }
}

/// RedstoneTimerBlockEntity.getTimeFormatted：不到 20 刻写刻数，否则秒（两位小数）。
fn time_text(g: &Gui, ticks: i32) -> String {
    let (k, v) = if ticks < 20 { ("ticks", ticks.to_string()) } else { ("seconds", format!("{:.2}", ticks as f64 / 20.0)) };
    g.tr(&format!("desc.immersiveengineering.info.{k}")).replacen("%1$s", &v, 1).replacen("%s", &v, 1)
}

/// 界面这边先记下配线（和方块那边同一个编码）。
fn set_local(v: &mut [i32; 8], out: usize, s: Option<(usize, bool)>) {
    let b = s.map_or(0, |(i, inv)| 0x80 | (inv as u32) << 4 | i as u32 & 15);
    let k = [2, 3, 4, 6][out / 4];
    let sh = out % 4 * 8;
    v[k] = ((v[k] as u32 & !(0xFF << sh)) | b << sh) as i32;
}

impl RsConfig {
    /// RedstoneSwitchboardScreen：底图、插口按钮、反相按钮、插好的线（插头 + 一条 5 宽的线），手上拿着的线跟着鼠标。
    fn draw_board(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let [l, t] = self.origin(g);
        let (mx, my) = g.mouse;
        if let Some(bg) = g.tex("ie/gui/switchboard") {
            cv.blit_sub(bg, l, t, 240.0, 138.0, 0.0, 0.0, 240.0, 138.0, WHITE);
        }
        let cable = |cv: &mut Canvas, a: (f32, f32), b: (f32, f32), c: u32| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let n = (dx * dx + dy * dy).sqrt().max(1e-6);
            // dir.zRot(±90) 再归一 × 2.5
            let (ox, oy) = (-dy / n * 2.5, dx / n * 2.5);
            cv.poly([(a.0 + ox, a.1 + oy), (b.0 + ox, b.1 + oy), (b.0 - ox, b.1 - oy), (a.0 - ox, a.1 - oy)], 0xFF00_0000 | c);
        };
        let plug = g.tex("ie/gui/sprites/switchboard/plug");
        if let Some(c) = self.plug {
            if let Some(r) = plug {
                cv.blit(r, l + 7.0 + c as f32 * 14.0, t + 31.0, 16.0, 16.0);
            }
            cable(cv, (l + 17.5 + c as f32 * 14.0, t + 42.0), (mx, my), FIREWORK[c]);
        }
        for (h, [x, y, w, hh]) in self.parts(g) {
            let name = match h {
                Hit::Inv(i) => if self.invert[i] { "invert" } else { "ident" },
                _ => "empty",
            };
            if let Some(r) = g.tex(&format!("ie/gui/sprites/switchboard/{name}")) {
                cv.blit(r, x, y, w, hh);
            }
        }
        for o in 0..16 {
            if let Some((i, _)) = board_setting(&self.v, o) {
                if let Some(r) = plug {
                    cv.blit(r, l + 7.0 + i as f32 * 14.0, t + 31.0, 16.0, 16.0);
                    cv.blit(r, l + 7.0 + o as f32 * 14.0, t + 87.0, 16.0, 16.0);
                }
                cable(cv, (l + 17.5 + i as f32 * 14.0, t + 42.0), (l + 17.5 + o as f32 * 14.0, t + 100.0), FIREWORK[i]);
            }
        }
        const GRAY_TEXT: u32 = 0xFF80_8080;
        let s = g.tr("desc.immersiveengineering.info.blockSide.io.input");
        g.text(cv, &s, l + 8.0, t + 4.0, GRAY_TEXT, true);
        let s = g.tr("desc.immersiveengineering.info.blockSide.io.output");
        g.text(cv, &s, l + 8.0, t + 74.0, GRAY_TEXT, true);
        if mx > l + 8.0 && mx < l + 232.0 && (my > t + 14.0 && my < t + 48.0 || my > t + 84.0 && my < t + 132.0) {
            let i = (((mx - l - 8.0) / 14.0) as usize).min(15);
            let output = my > t + 48.0;
            let head = format!(
                "{} {}",
                g.tr(&format!("gui.immersiveengineering.config.redstone_color_{}", if output { "output" } else { "input" })),
                g.tr(&format!("color.minecraft.{}", DYES[i]))
            );
            let mut v = vec![(head, GRAY)];
            if output {
                let k = if self.invert[i] { "invertedOn" } else { "invertedOff" };
                v.push((g.tr(&format!("chat.immersiveengineering.info.rsSignal.{k}")), 0xFF55_5555));
            }
            tooltip(g, cv, &v, mx, my, true);
        }
    }
}
