//! 模组菜单的界面（openspec 变更 mod-menus，design.md D3）：按菜单类型排格子、按格子的规则判断、画背景和标题。
//! 点击、拖动、双击、数字键都走 `Screen` 原来的那一套。

use super::{Screen, SlotRef};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::modgfx::ModGfx;
use glam::IVec3;
use modapi::client::GuiGraphics;
use modapi::client::menu::{MenuPart, MenuScreen, MenuScreens};
use sim::level::Level;
use ::game::menu::Container;
use sim::menu::{MenuKey, MenuLogic, MenuType, MenuTypes, SlotAt};
use sim::uses::Menu;
use std::sync::Arc;
use world::BlockId;

/// 开着的模组菜单：格子和界面。
#[derive(Clone)]
pub(super) struct ModMenu {
    ty: MenuType,
    look: MenuScreen,
}

impl ModMenu {
    /// 每开一次界面只调一次：自己画的（`MenuPainter`）在这里问大小。格子用容器那一份（规则现算的在容器打开时问过了，
    /// 它说打不开时容器里没有类型，这里也不打开）。
    fn of(key: MenuKey, c: &Container) -> Option<Self> {
        let hooks = crate::hooks::shared();
        let mut m = Self { ty: c.mod_type()?.clone(), look: MenuScreens::get(&hooks, key)?.clone() };
        if let Some(p) = &m.look.painter {
            m.look.size = p.open()?;
        }
        Some(m)
    }

    pub(super) fn of_menu(menu: Menu, c: &Container) -> Option<Box<Self>> {
        match menu {
            Menu::Mod(_, key) => Self::of(key, c).map(Box::new),
            _ => None,
        }
    }

    /// 界面的宽、高和格子。
    pub(super) fn layout(&self) -> (f32, f32, Vec<(SlotRef, f32, f32)>) {
        let slots = self
            .ty
            .slots
            .iter()
            .map(|s| {
                let r = match s.at {
                    SlotAt::Container(k) => SlotRef::Box(k as usize),
                    SlotAt::Player(k) => SlotRef::Inv(k as usize),
                };
                (r, s.x as f32, s.y as f32)
            })
            .collect();
        (self.look.size.0 as f32, self.look.size.1 as f32, slots)
    }

}

impl Screen {
    /// 打开方块的界面。模组菜单没有注册界面时不打开，写一条警告（26.3 `MenuScreens.create`）；界面自己说打不开的也不打开，
    /// 警告由它写。
    pub fn try_block(menu: Menu, block: BlockId, lv: &Level, gui_size: (f32, f32), books: &[[bool; 2]; 4]) -> Option<Self> {
        let Menu::Mod(p, key) = menu else { return Some(Self::block(menu, block, lv, gui_size, books)) };
        let hooks = crate::hooks::shared();
        if MenuTypes::of(&hooks).get(key).is_none() || MenuScreens::get(&hooks, key).is_none() {
            let id = MenuTypes::of(&hooks).id(key).map_or_else(String::new, |i| i.as_str().to_owned());
            let IVec3 { x, y, z } = p;
            world::log::warn(format!("菜单 {id} 没有注册界面，({x},{y},{z}) 的方块不打开"));
            return None;
        }
        Some(Self::block(menu, block, lv, gui_size, books)).filter(|s| s.mod_menu.is_some())
    }

    /// 规则现算的菜单（`MenuLogic`），每刻要问它还能不能开着。
    pub fn menu_logic(&self) -> Option<Arc<dyn MenuLogic>> {
        self.c.logic()
    }

    /// 模组菜单的标题：方块实体的自定义名字，没有就是类型的翻译键。
    pub(crate) fn mod_menu_title(&self, gui: &Gui) -> String {
        match self.c.title {
            0 => self.mod_title().map_or_else(String::new, |k| gui.tr(k)),
            t => sim::item::title_text(t).to_string(),
        }
    }

    /// 自己画的界面，格子上面的那一半。
    pub(super) fn draw_mod_menu_above(&self, gui: &mut Gui, cv: &mut Canvas) {
        if let Some(p) = self.mod_menu.as_ref().and_then(|m| m.look.painter.as_ref()) {
            p.draw(&mut ModGfx::new(gui, cv), MenuPart::Above);
        }
    }

    /// 自己画的界面关上了。
    pub(super) fn close_mod_menu(&self) {
        if let Some(p) = self.mod_menu.as_ref().and_then(|m| m.look.painter.as_ref()) {
            p.close();
        }
    }

    /// 画背景和两行标题（`AbstractContainerScreen.extractBackground`、`extractLabels`）；自己画的交给它。
    pub(super) fn draw_mod_menu(&self, gui: &mut Gui, cv: &mut Canvas) {
        let Some(m) = &self.mod_menu else { return };
        let look = &m.look;
        if let Some(p) = &look.painter {
            let part = MenuPart::Below { mouse: (gui.mouse.0 as i32, gui.mouse.1 as i32), partial: gui.partial };
            return p.draw(&mut ModGfx::new(gui, cv), part);
        }
        let (l, t) = (self.left as i32, self.top as i32);
        let title = self.mod_menu_title(gui);
        let own = gui.tr("container.inventory");
        let mut g = ModGfx::new(gui, cv);
        g.blit(&look.texture, l, t, 0.0, 0.0, look.size.0, look.size.1, look.texture_size.0, look.texture_size.1, 0xFFFF_FFFF);
        g.text(&title, l + look.title.0, t + look.title.1, look.label_color, false);
        g.text(&own, l + look.inventory_label.0, t + look.inventory_label.1, look.label_color, false);
    }
}
