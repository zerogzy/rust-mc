//! 挂在物品栏界面旁边的一块面板（openspec 变更 curios-mod，design.md D4）：给玩家加了格子的模组
//! （[`Registrar::player_slots`](crate::Registrar::player_slots)）用它把格子摆出来。
//!
//! NeoForge 里 Curios 自己开一个换掉物品栏的 `CuriosScreen`；这里物品栏还是引擎的，面板只说格子摆在哪、背板怎么画。
//! 坐标都相对物品栏界面的左上角，在界面左边的是负的。面板开着时创造物品栏翻到生存那一面、配方书收起来，归引擎管。

use super::GuiGraphics;
use super::key::KeyInput;
use crate::{ExtraSlots, SlotTable};

/// 画的时候给面板的。
pub struct PanelView<'a> {
    /// 物品栏界面的左上角。
    pub left: i32,
    pub top: i32,
    pub mouse: (f32, f32),
    pub slots: &'a ExtraSlots,
}

impl PanelView<'_> {
    /// 鼠标在不在这一块里（相对界面左上角）。
    pub fn over(&self, [x, y, w, h]: [i32; 4]) -> bool {
        let (mx, my) = (self.mouse.0 - (self.left + x) as f32, self.mouse.1 - (self.top + y) as f32);
        mx >= 0.0 && my >= 0.0 && mx < w as f32 && my < h as f32
    }
}

/// 点在面板上要做的事。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelAction {
    /// 打开、关上面板。
    Toggle,
    /// 第几格显不显示。
    ToggleVisible(usize),
}

pub trait SidePanel: Send + Sync {
    /// 开关按钮在哪；`creative` 是创造物品栏的生存那一页。
    fn button(&self, creative: bool) -> [i32; 4];
    /// `hovered` 是鼠标在按钮上。
    fn render_button(&self, g: &mut dyn GuiGraphics, x: i32, y: i32, hovered: bool);
    /// 面板占的地方。
    fn area(&self) -> [i32; 4];
    /// 第 `k` 格摆在哪。
    fn slot_at(&self, k: usize) -> (i32, i32);
    /// 背板，在格子和物品前面。
    fn render(&self, g: &mut dyn GuiGraphics, v: &PanelView);
    /// 第 `k` 格空着时的图标，`x`、`y` 是屏幕上的。
    fn render_slot_icon(&self, _g: &mut dyn GuiGraphics, _slots: &ExtraSlots, _k: usize, _x: i32, _y: i32) {}
    /// 盖在物品上面的。
    fn render_over(&self, _g: &mut dyn GuiGraphics, _v: &PanelView) {}
    /// 鼠标停在面板上时的提示；`slot` 是鼠标下面那个空格。
    fn tooltip(&self, _g: &mut dyn GuiGraphics, _v: &PanelView, _slot: Option<usize>) -> Option<String> {
        None
    }
    /// 开着时左键点下去，坐标相对界面左上角。返回 `None` 就照常点格子。
    fn mouse_pressed(&self, _x: f32, _y: f32) -> Option<PanelAction> {
        None
    }
    /// 开着时这个键关掉界面。
    fn closes(&self, _key: &KeyInput) -> bool {
        false
    }
    /// 物品提示里加的几行：`tr` 翻译，`fits` 问第几格放不放得进这件东西。
    fn item_lines(&self, _tr: &dyn Fn(&str) -> String, _slots: &SlotTable, _fits: &dyn Fn(usize) -> bool) -> Vec<(String, u32)> {
        Vec::new()
    }
}

/// 登记的面板，只有一块。
#[derive(Default)]
pub struct Panel(Option<(&'static str, Box<dyn SidePanel>)>);

impl Panel {
    pub(super) fn register(&mut self, module: &'static str, p: Box<dyn SidePanel>) -> Result<(), String> {
        if let Some((had, _)) = &self.0 {
            return Err(format!("模组 {module} 登记物品栏旁边的面板：{had} 已经登记过了，只能有一块"));
        }
        self.0 = Some((module, p));
        Ok(())
    }

    pub fn get(&self) -> Option<&dyn SidePanel> {
        self.0.as_ref().map(|(_, p)| &**p)
    }
}
