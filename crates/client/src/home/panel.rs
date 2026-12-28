//! 老模组机器的界面：农夫乐事厨锅、森罗厨具架、沉浸工程（ie.rs）、通用机械（mek.rs）。格子照样归 gui/screen.rs 管，这里管格子以外的。
//! 机器里的数据每帧从 Level 抄一份（sync）。

use glam::IVec3;
use sim::food::home::Home;
use sim::level::{Kind, kind};
use sim::place::Edits;
use winit::keyboard::KeyCode;
use world::BlockId;

use super::{Do, inside};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::Edit;
use crate::gui::screen::{SlotRef, stack_lines, tooltip};
use crate::inventory::{Inventory, Slot};

const WHITE: u32 = 0xFFFF_FFFF;
const DARK: u32 = 0xFF40_4040;

pub struct Panel {
    pub kind: Kind,
    pub pos: IVec3,
    home: Home,
    /// 农夫乐事厨锅：底下有火。
    hot: bool,
    /// 森罗烧烤厨具架：架子里的东西和过滤（每帧从 Level 抄）；鼠标上有没有拿着东西（点空格子清过滤要空手）。
    rack: Vec<Slot>,
    pub carrying: bool,
    /// 沉浸工程的机器界面。
    ie: Option<super::ie::IeGui>,
    /// 通用机械的界面。
    mek: Option<super::mek::MekGui>,
}

/// AdvancedRackMenu 的仓位：上排 5 格调料、下排 4 格厨具（相对界面左上角）。
const RACK_SLOTS: [[f32; 2]; 9] = [[26.0, 29.0], [59.0, 29.0], [90.0, 29.0], [121.0, 29.0], [153.0, 29.0], [24.0, 110.0], [60.0, 110.0], [108.0, 110.0], [144.0, 110.0]];
const DEPOSIT: [f32; 4] = [89.0, 65.0, 16.0, 16.0];

impl Panel {
    pub fn new(pos: IVec3, id: BlockId) -> Self {
        Self {
            kind: kind(id),
            pos,
            home: Home::default(),
            hot: false,
            rack: Vec::new(),
            carrying: false,
            ie: (kind(id) == Kind::IeMultiblock || sim::tech::tk(id) == sim::tech::Tk::Desk || sim::tech::crates::is_crate(id) || matches!(sim::tech::tk(id), sim::tech::Tk::Sorter | sim::tech::Tk::FluidSorter | sim::tech::Tk::Batcher | sim::tech::Tk::LogicUnit | sim::tech::Tk::CircuitTable | sim::tech::Tk::Cloche | sim::tech::Tk::Toolbox | sim::tech::Tk::CraftTable)).then(|| super::ie::IeGui::new(pos, id)).flatten(),
            mek: super::mek::MekGui::new(pos, id),
        }
    }

    /// 宽、高、自己的格子、背包左上角。
    pub fn layout(&self) -> (f32, f32, Vec<(SlotRef, f32, f32)>, [f32; 2]) {
        if let Some(m) = &self.mek {
            return m.layout();
        }
        if let Some(ie) = &self.ie {
            return ie.layout();
        }
        let row = |n: usize, w: usize, x: f32, y: f32, o: usize| (0..n).map(move |i| (SlotRef::Box(i + o), x + (i % w) as f32 * 18.0, y + (i / w) as f32 * 18.0));
        match self.kind {
            // CookingPotMenu：六格原料、盛好的饭、容器、出口
            Kind::FdPot => (
                176.0,
                166.0,
                row(6, 3, 30.0, 17.0, 0).chain([(SlotRef::Box(6), 124.0, 26.0), (SlotRef::Box(7), 92.0, 55.0), (SlotRef::Box(8), 124.0, 55.0)]).collect(),
                [8.0, 84.0],
            ),
            Kind::KgRack => (194.0, 235.0, RACK_SLOTS.iter().enumerate().map(|(i, &[x, y])| (SlotRef::Box(i), x, y)).collect(), [26.0, 153.0]),
            _ => (176.0, 166.0, vec![(SlotRef::Box(0), 48.0, 35.0), (SlotRef::Box(1), 108.0, 35.0)], [8.0, 84.0]),
        }
    }

    /// 快捷栏比背包低多少（原版 58；厨具架的界面是 57）。
    pub fn hotbar_gap(&self) -> f32 {
        if self.kind == Kind::KgRack { 57.0 } else { 58.0 }
    }

    /// 界面往左挪多少（AdvancedRackScreen.init：leftPos = width / 2 - 106）。
    pub fn nudge(&self) -> f32 {
        if self.kind == Kind::KgRack { -9.0 } else { 0.0 }
    }

    /// 格子里东西的名字后面接的字（电弧炉的进度）。
    pub fn slot_suffix(&self, k: usize) -> Option<String> {
        self.ie.as_ref().and_then(|ie| ie.slot_suffix(k))
    }

    /// 抄一份机器现在的样子。
    pub fn sync(&mut self, e: &Edits, inv: &Inventory) {
        if let Some(m) = &mut self.mek {
            return m.sync(e);
        }
        if let Some(ie) = &mut self.ie {
            ie.carrying = inv.carried.is_some();
            ie.carried = inv.carried;
            return ie.sync(e);
        }
        self.home = e.lv.home_at(self.pos).clone();
        self.hot = self.kind == Kind::FdPot && e.heated(self.pos, false);
        if self.kind == Kind::KgRack {
            self.rack = e.lv.entities.get(&self.pos).map_or_else(Vec::new, |b| b.items.clone());
            self.rack.resize(2 * sim::food::kg::RACK, None);
        }
    }

    /// 正在打字的单行框；留言框另算（key、ime）。
    pub fn field(&mut self) -> Option<&mut Edit> {
        if let Some(ie) = &mut self.ie {
            return ie.field();
        }
        None
    }

    /// 沉浸工程的界面（货架、木箱名字）。
    /// 格子提示整个换掉（分拣器开了标签的过滤格）。
    pub fn slot_lines(&self, g: &Gui, k: usize, s: &sim::item::Stack) -> Option<Vec<(String, u32)>> {
        self.ie.as_ref()?.slot_lines(g, k, s)
    }

    pub fn circuit_char(&mut self, g: &Gui, ch: char, out: &mut Vec<Do>) -> bool {
        self.ie.as_mut().is_some_and(|ie| ie.circuit_char(g, ch, out))
    }

    pub fn circuit_flush(&mut self, out: &mut Vec<Do>) {
        if let Some(m) = &mut self.mek {
            m.flush(out);
        }
        if let Some(ie) = &mut self.ie {
            ie.circuit_flush(out);
        }
    }

    /// 画在格子里的东西上面的（通用机械的窗口）。
    pub fn draw_over(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        if let Some(m) = &mut self.mek {
            m.draw_over(g, cv, l, t);
        }
    }

    /// 界面外面也算界面的地方（点了不扔东西）。
    pub fn covers(&self, x: f32, y: f32) -> bool {
        self.mek.as_ref().is_some_and(|m| m.covers(x, y))
    }

    /// 挡住下面格子的窗口。
    pub fn blocks(&self, x: f32, y: f32) -> bool {
        self.mek.as_ref().is_some_and(|m| m.window_covers(x, y))
    }

    /// 测试用：打开面配置窗口。
    pub fn mek_open_side(&mut self) {
        if let Some(m) = &mut self.mek {
            m.open_side();
        }
    }

    pub fn right_clicks(&self) -> bool {
        self.mek.is_some()
    }

    pub fn ie(&self) -> Option<&super::ie::IeGui> {
        self.ie.as_ref()
    }

    pub fn typing(&self) -> Option<[f32; 4]> {
        self.ie.as_ref()?.typing()
    }

    /// 要的话就吃掉这个键。
    pub fn key(&mut self, code: KeyCode, text: Option<&str>) -> bool {
        self.mek.as_mut().is_some_and(|m| m.key(code, text))
    }

    pub fn wheel(&mut self, dy: f32, out: &mut Vec<Do>) {
        if self.mek.as_mut().is_some_and(|m| m.wheel(dy)) {
            return;
        }
        if let Some(ie) = &mut self.ie {
            ie.wheel(dy, out);
        }
    }

    pub fn release(&mut self) -> bool {
        self.ie.as_mut().is_some_and(|ie| std::mem::take(&mut ie.dragging))
    }

    /// 按着鼠标拖（无线电塔的频率条）。返回 true = 在拖。
    pub fn drag_ie(&mut self, x: f32, y: f32, out: &mut Vec<Do>) -> bool {
        self.ie.as_mut().is_some_and(|ie| ie.drag(x, y, out))
    }

    /// 左键点在 (x, y)（相对界面左上角）。返回 true = 点在控件上了。
    pub fn click(&mut self, g: &mut Gui, x: f32, y: f32, shift: bool, right: bool, out: &mut Vec<Do>) -> bool {
        let at = [x, y];
        if let Some(m) = &mut self.mek {
            return m.click(g, x, y, shift, right, out);
        }
        if right {
            return false;
        }
        if let Some(ie) = &mut self.ie {
            return ie.click(x, y, shift, out);
        }
        match self.kind {
            // AdvancedRackScreen.mouseClicked：回收；AdvancedRackMenu.clicked：空手点空着、有过滤的格子 = 忘掉过滤
            Kind::KgRack => {
                if inside(DEPOSIT, at) {
                    out.push(Do::RackDeposit(self.pos));
                } else if let Some(k) = (0..sim::food::kg::RACK).find(|&k| inside([RACK_SLOTS[k][0] - 1.0, RACK_SLOTS[k][1] - 1.0, 18.0, 18.0], at))
                    && !self.carrying
                    && self.rack[k].is_none()
                    && self.rack[sim::food::kg::RACK + k].is_some()
                {
                    out.push(Do::RackForget(self.pos, k));
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }

    // ---------------- 画 ----------------

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, (mx, my): (f32, f32)) {
        if let Some(m) = &mut self.mek {
            m.hover(mx - l, my - t);
            return m.draw(g, cv, l, t);
        }
        if let Some(ie) = &mut self.ie {
            ie.hover(mx - l, my - t);
            return ie.draw(g, cv, l, t);
        }
        match self.kind {
            Kind::FdPot => self.draw_pot(g, cv, l, t),
            Kind::KgRack => self.draw_rack(g, cv, l, t, [mx - l, my - t]),
            _ => {}
        }
    }

    /// 农夫乐事厨锅（CookingPotScreen.renderBg / renderLabels）。
    fn draw_pot(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        let Some(tex) = g.tex("fd/gui/cooking_pot") else { return };
        cv.blit_sub(tex, l, t, 176.0, 166.0, 0.0, 0.0, 176.0, 166.0, WHITE);
        if self.hot {
            cv.blit_sub(tex, l + 47.0, t + 55.0, 17.0, 15.0, 176.0, 0.0, 17.0, 15.0, WHITE);
        }
        let (i, j) = (self.home.time as f32, self.home.need as f32);
        let w = if i > 0.0 && j > 0.0 { (i * 24.0 / j).floor() } else { 0.0 };
        cv.blit_sub(tex, l + 89.0, t + 25.0, w + 1.0, 17.0, 176.0, 15.0, w + 1.0, 17.0, WHITE);
        let s = g.tr("farmersdelight.container.cooking_pot");
        g.text(cv, &s, l + 28.0, t + 6.0, DARK, false);
        let own = g.tr("container.inventory");
        g.text(cv, &own, l + 8.0, t + 166.0 - 96.0 + 2.0, DARK, false);
    }

    /// 森罗烧烤高级厨具架（AdvancedRackScreen.renderBg）：底图、回收按钮、仓位底色、空格子上半透明的过滤。
    fn draw_rack(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, at: [f32; 2]) {
        if let Some(tex) = g.tex("grilling/gui/advanced_rack_settings") {
            cv.blit_sub(tex, l, t, 194.0, 235.0, 0.0, 0.0, 194.0, 235.0, WHITE);
        }
        let on = inside(DEPOSIT, at);
        if let Some(r) = g.tex(if on { "grilling/gui/advanced_rack_deposit_selected" } else { "grilling/gui/advanced_rack_deposit" }) {
            cv.blit(r, l + DEPOSIT[0], t + DEPOSIT[1], 16.0, 16.0);
        }
        for (k, &[x, y]) in RACK_SLOTS.iter().enumerate() {
            let (x, y) = (l + x, t + y);
            cv.fill(x, y, x + 16.0, y + 16.0, 0x8066_6666);
            if self.rack[k].is_none()
                && let Some(f) = self.rack[sim::food::kg::RACK + k]
            {
                g.item(cv, f, x, y, 0.0);
                cv.fill(x, y, x + 16.0, y + 16.0, 0x6610_1418);
            }
        }
    }

    /// 厨具架的数量（AdvancedRackScreen.drawCount：一件也写 1）。
    pub fn draw_rack_counts(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        for (k, &[x, y]) in RACK_SLOTS.iter().enumerate() {
            if let Some(s) = self.rack[k].filter(|s| s.count == 1) {
                let n = s.count.to_string();
                let w = g.text_width(&n);
                g.text(cv, &n, l + x + 16.0 - w, t + y + 8.0, WHITE, true);
            }
        }
    }

    /// 鼠标停在控件上的说明。
    pub fn tooltip(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, (mx, my): (f32, f32)) {
        if let Some(m) = &self.mek {
            m.tooltip(g, cv, l, t, (mx, my));
            return;
        }
        if let Some(ie) = &self.ie {
            ie.tooltip(g, cv, l, t, (mx, my));
            return;
        }
        let at = [mx - l, my - t];
        let mut v: Vec<(String, u32)> = Vec::new();
        match self.kind {
            // 空格子上显示过滤是什么；回收按钮
            Kind::KgRack => {
                if let Some(f) = (0..sim::food::kg::RACK).find(|&k| inside([RACK_SLOTS[k][0], RACK_SLOTS[k][1], 16.0, 16.0], at)).filter(|&k| self.rack[k].is_none()).and_then(|k| self.rack[sim::food::kg::RACK + k]) {
                    let lines = stack_lines(g, &f);
                    tooltip(g, cv, &lines, mx, my, true);
                } else if inside(DEPOSIT, at) {
                    v.push((g.tr("gui.kaleidoscope_grilling.rack_deposit"), WHITE));
                    tooltip(g, cv, &v, mx, my, true);
                }
                return;
            }
            Kind::FdPot => {
                if inside([47.0, 55.0, 17.0, 15.0], at) {
                    v.push((g.tr(if self.hot { "farmersdelight.container.cooking_pot.heated" } else { "farmersdelight.container.cooking_pot.not_heated" }), WHITE));
                }
                tooltip(g, cv, &v, mx, my, true);
                return;
            }
            _ => {}
        }
    }
}
