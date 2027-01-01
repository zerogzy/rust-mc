//! 老模组机器的界面：沉浸工程（ie.rs）、通用机械（mek.rs）。格子照样归 gui/screen.rs 管，这里管格子以外的。
//! 机器里的数据每帧从 Level 抄一份（sync）。

use glam::IVec3;
use sim::level::{Kind, kind};
use sim::place::Edits;
use winit::keyboard::KeyCode;
use world::BlockId;

use super::Do;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::Edit;
use crate::gui::screen::SlotRef;
use crate::inventory::Inventory;

const WHITE: u32 = 0xFFFF_FFFF;
const DARK: u32 = 0xFF40_4040;

pub struct Panel {
    pub kind: Kind,
    pub pos: IVec3,
    /// 沉浸工程的机器界面。
    ie: Option<super::ie::IeGui>,
    /// 通用机械的界面。
    mek: Option<super::mek::MekGui>,
}

impl Panel {
    pub fn new(pos: IVec3, id: BlockId) -> Self {
        Self {
            kind: kind(id),
            pos,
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
        (176.0, 166.0, vec![(SlotRef::Box(0), 48.0, 35.0), (SlotRef::Box(1), 108.0, 35.0)], [8.0, 84.0])
    }

    /// 格子里东西的名字后面接的字（电弧炉的进度）。
    pub fn slot_suffix(&self, k: usize) -> Option<String> {
        self.ie.as_ref().and_then(|ie| ie.slot_suffix(k))
    }

    /// 抄一份机器现在的样子。
    pub fn sync(&mut self, e: &Edits, inv: &Inventory, all: &sim::enchantment::Enchantments) {
        if let Some(m) = &mut self.mek {
            return m.sync(e);
        }
        if let Some(ie) = &mut self.ie {
            ie.carrying = inv.carried.is_some();
            ie.carried = inv.carried.clone();
            return ie.sync(e, all);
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
        if let Some(m) = &mut self.mek {
            return m.click(g, x, y, shift, right, out);
        }
        if right {
            return false;
        }
        if let Some(ie) = &mut self.ie {
            return ie.click(x, y, shift, out);
        }
        false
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
    }
}
