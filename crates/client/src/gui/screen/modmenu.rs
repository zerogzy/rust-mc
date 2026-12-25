//! 模组菜单的界面（openspec 变更 mod-menus，design.md D3）：按菜单类型排格子、按格子的规则判断、画背景和标题。
//! 点击、拖动、双击、数字键都走 `Screen` 原来的那一套。

use super::{Screen, SlotRef};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::modgfx::ModGfx;
use crate::inventory::{Inventory, max_stack};
use glam::IVec3;
use modapi::client::GuiGraphics;
use modapi::client::menu::{MenuPart, MenuScreen, MenuScreens};
use sim::item::{Slot, Stack};
use sim::level::Level;
use sim::menu::{MenuKey, MenuLogic, MenuSlot, MenuType, MenuTypes, PLAYER_SLOTS, SlotAt};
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
    /// 每开一次界面只调一次：规则现算的（`MenuLogic`）、自己画的（`MenuPainter`）在这里问格子和大小。
    fn of(key: MenuKey) -> Option<Self> {
        let hooks = crate::hooks::shared();
        let mut m = Self { ty: MenuTypes::of(&hooks).get(key)?.clone(), look: MenuScreens::get(&hooks, key)?.clone() };
        if let Some(l) = &m.ty.logic {
            m.ty.slots = l.slots().filter(|v| !v.iter().any(|s| matches!(s.at, SlotAt::Player(k) if k >= PLAYER_SLOTS)))?;
        }
        if let Some(p) = &m.look.painter {
            m.look.size = p.open()?;
        }
        Some(m)
    }

    pub(super) fn of_menu(menu: Menu) -> Option<Box<Self>> {
        match menu {
            Menu::Mod(_, key) => Self::of(key).map(Box::new),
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

    /// 菜单里第一个指向容器第 `k` 格的格子是第几个。
    fn index(&self, k: usize) -> Option<usize> {
        self.ty.slots.iter().position(|s| s.at == SlotAt::Container(k as u8))
    }

    /// 容器第 `k` 格的规则：菜单里第一个指向它的格子。
    fn rule(&self, k: usize) -> Option<&MenuSlot> {
        self.ty.slots.get(self.index(k)?)
    }

    /// 容器第 `k` 格收不收（`Slot.mayPlace`）。`len` 是方块实体的格子数，菜单多写的格子什么也不收（收了就丢了）。
    pub(super) fn may_place(&self, k: usize, id: BlockId, len: usize) -> bool {
        let s = Stack::new(id, 1);
        match &self.ty.logic {
            Some(l) => k < len && self.index(k).is_some_and(|i| l.may_place(i, &s)),
            None => k < len && self.rule(k).and_then(|s| s.may_place).is_none_or(|f| f(&s)),
        }
    }

    /// 容器第 `k` 格最多几个（`Slot.getMaxStackSize(ItemStack)`：格子的上限和物品的上限取小的）。
    pub(super) fn max(&self, k: usize, id: BlockId) -> u8 {
        let most = match &self.ty.logic {
            Some(l) => self.index(k).map(|i| l.max(i, &Stack::new(id, 1))),
            None => self.rule(k).and_then(|s| s.max),
        };
        most.map_or(max_stack(id), |m| m.min(max_stack(id)))
    }

    /// 规则现算的菜单。
    pub(super) fn logic(&self) -> Option<&Arc<dyn MenuLogic>> {
        self.ty.logic.as_ref()
    }

    /// Shift 点第 `i` 个格子依次试哪几段（`quickMoveStack`）。
    pub(super) fn quick_ranges(&self, i: usize, id: BlockId) -> Vec<(usize, usize, bool)> {
        let n = self.ty.slots.len();
        (self.ty.quick_move)(i, &Stack::new(id, 1)).into_iter().map(|m| (m.start.min(n), m.end.min(n), m.reverse)).filter(|m| m.0 < m.1).collect()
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
        self.mod_menu.as_ref()?.logic().cloned()
    }

    /// Shift 点第 `i` 个格子，规则现算的菜单整个交给它搬。不是这种菜单时返回 false。
    pub(super) fn logic_move(&mut self, inv: &mut Inventory, i: usize) -> bool {
        let Some(l) = self.menu_logic() else { return false };
        let at: Vec<SlotRef> = self.slots.iter().map(|s| s.0).collect();
        let was: Vec<Slot> = at.iter().map(|&r| self.get_raw(inv, r)).collect();
        if was[i].is_none() {
            return true;
        }
        let mut now = was.clone();
        l.quick_move(i, &mut now);
        let changed: Vec<usize> = (0..at.len()).filter(|&k| was[k] != now[k]).collect();
        // 动了锁着的格子、方块实体没有的格子：写不进去会丢东西，整个不算
        if !changed.iter().any(|&k| self.locked(at[k]) || matches!(at[k], SlotRef::Box(b) if b >= self.bag.len())) {
            for k in changed {
                self.set(inv, at[k], now[k]);
            }
        }
        true
    }

    /// 模组菜单的标题：方块实体的自定义名字，没有就是类型的翻译键。
    pub(crate) fn mod_menu_title(&self, gui: &Gui) -> String {
        match self.title {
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
