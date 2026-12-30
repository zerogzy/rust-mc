//! 模组菜单的界面（openspec 变更 mod-menus，design.md D3）：按菜单类型排格子、按格子的规则判断、画背景和标题。
//! 点击、拖动、双击、数字键都走 `Screen` 原来的那一套。

use super::{Screen, SlotRef};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::modgfx::ModGfx;
use crate::inventory::Inventory;
use glam::IVec3;
use crate::replica::maps::Pictures;
use modapi::client::{GuiGraphics, MapData};
use modapi::client::menu::{BlockMenuView, EntityMenuView, MenuClick, MenuPainter, MenuPart, MenuScreen, MenuScreens, MenuView};
use sim::level::{BlockEntity, Level};
use ::game::menu::Container;
use sim::menu::{MenuKey, MenuType, MenuTypes, SlotAt};
use sim::uses::Menu;
use sim::item::Slot;
use std::sync::Arc;
use world::BlockId;

/// 开着的模组菜单：格子和界面。
#[derive(Clone)]
pub(super) struct ModMenu {
    ty: MenuType,
    look: MenuScreen,
    /// 对着的方块实体（服务端发来的那份），每帧更新。
    seen: Option<BlockEntity>,
    /// 合成菜单每个原料格里地图的图，每帧更新。
    maps: Vec<Option<Arc<dyn MapData>>>,
}

impl ModMenu {
    /// 每开一次界面只调一次：自己画的（`MenuPainter`）在这里问大小。格子用容器那一份（规则现算的在容器打开时问过了，
    /// 它说打不开时容器里没有类型，这里也不打开）。
    fn of(key: MenuKey, c: &Container) -> Option<Self> {
        let hooks = crate::hooks::shared();
        let mut m = Self { ty: c.mod_type()?.clone(), look: MenuScreens::get(&hooks, key)?.clone(), seen: None, maps: Vec::new() };
        if let Some(p) = &m.look.painter {
            m.look.size = p.open()?;
        }
        Some(m)
    }

    pub(super) fn of_menu(menu: Menu, c: &Container) -> Option<Box<Self>> {
        match menu {
            Menu::Mod(_, key) | Menu::Entity(_, key) | Menu::Block(_, key, _) => Self::of(key, c).map(Box::new),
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
                    SlotAt::Input(k) => SlotRef::Craft(k as usize),
                    SlotAt::Result => SlotRef::Result,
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
        let (Menu::Mod(_, key) | Menu::Entity(_, key) | Menu::Block(_, key, _)) = menu else { return Some(Self::block(menu, block, lv, gui_size, books)) };
        let hooks = crate::hooks::shared();
        if MenuTypes::of(&hooks).get(key).is_none() || MenuScreens::get(&hooks, key).is_none() {
            let id = MenuTypes::of(&hooks).id(key).map_or_else(String::new, |i| i.as_str().to_owned());
            let on = match menu {
                Menu::Entity(id, _) => format!("编号 {id} 的生物"),
                m => {
                    let IVec3 { x, y, z } = m.pos();
                    format!("({x},{y},{z}) 的方块")
                }
            };
            world::log::warn(format!("菜单 {id} 没有注册界面，{on}不打开"));
            return None;
        }
        Some(Self::block(menu, block, lv, gui_size, books)).filter(|s| s.mod_menu.is_some())
    }

    /// 开着的模组菜单对着哪一格。
    pub fn mod_menu_at(&self) -> Option<IVec3> {
        match self.menu {
            Some(Menu::Mod(p, _)) => Some(p),
            _ => None,
        }
    }

    /// 画之前给它看那一格的方块实体。
    pub fn watch(&mut self, b: Option<BlockEntity>) {
        if let Some(m) = &mut self.mod_menu {
            m.seen = b;
        }
    }

    /// 画之前给对着方块的合成菜单看原料格里地图的图；别的菜单不用。
    pub fn watch_maps(&mut self, inv: &Inventory, maps: &Pictures) {
        if let (Some(m), Some(Menu::Block(..))) = (&mut self.mod_menu, self.menu) {
            let of = |s: &Slot| s.filter(|s| s.name() == "filled_map").and_then(|s| maps.shared(s.tag)).map(|p| p as Arc<dyn MapData>);
            m.maps = inv.craft[..m.ty.inputs()].iter().map(of).collect();
        }
    }

    /// 模组菜单里的动物：画在哪（左、上、右、下）、哪一种、一格几像素。
    pub(super) fn mod_portrait(&self) -> Option<([f32; 4], sim::mob::Kind, f32)> {
        let m = self.mod_menu.as_ref()?;
        let (e, b) = (m.look.entity.as_ref()?, m.seen.as_ref()?);
        let (l, t) = (self.left, self.top);
        let [x, y, w, h] = e.at.map(|v| v as f32);
        let view = MenuView { left: l as i32, top: t as i32, items: &b.items, extra: &b.extra };
        (e.show)(&view).then_some(([l + x, t + y, l + x + w, t + y + h], e.kind, e.size as f32))
    }

    /// 模组菜单的格子空着时画什么（`Slot.getNoItemIcon`）。
    pub(super) fn mod_slot_icon(&self, r: SlotRef) -> Option<&'static str> {
        let SlotRef::Box(k) = r else { return None };
        self.mod_menu.as_ref()?.ty.slots.iter().find(|s| s.at == SlotAt::Container(k as u8))?.no_item_icon
    }

    /// 问自己画的界面怎么处理这一次鼠标按下。
    pub(super) fn mod_menu_clicked(&self, mx: f32, my: f32, button: u8) -> MenuClick {
        self.painter().map_or(MenuClick::Pass, |p| p.mouse_clicked((mx as i32, my as i32), button))
    }

    /// 按着键挪动鼠标，自己画的界面用掉了没有。
    pub(super) fn mod_menu_dragged(&self, mx: f32, my: f32) -> bool {
        self.painter().is_some_and(|p| p.mouse_dragged((mx as i32, my as i32)))
    }

    pub(super) fn mod_menu_released(&self) {
        if let Some(p) = self.painter() {
            p.mouse_released();
        }
    }

    /// 滚轮，自己画的界面用掉了没有。
    pub(super) fn mod_menu_scrolled(&self, mx: f32, my: f32, dy: f32) -> bool {
        self.painter().is_some_and(|p| p.mouse_scrolled((mx as i32, my as i32), dy))
    }

    /// 模组菜单的标题：方块实体的自定义名字，没有就是类型的翻译键。对着生物的、对着方块的合成菜单：规则给的标题（纯文字的发过来在 `title` 里），没有就是
    /// `container.<命名空间>.<路径>`。
    pub(crate) fn mod_menu_title(&self, gui: &Gui) -> String {
        if let Some(Menu::Entity(_, key) | Menu::Block(_, key, _)) = self.menu {
            let own = || MenuTypes::of(&crate::hooks::shared()).id(key).map_or_else(String::new, |i| gui.tr(&format!("container.{}.{}", i.namespace(), i.path())));
            if self.c.title != 0 {
                return sim::item::title_text(self.c.title).to_string();
            }
            return self.given_title(&|key, args| crate::commands::fill(gui.tr(key), args)).unwrap_or_else(own);
        }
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

    fn painter(&self) -> Option<&dyn MenuPainter> {
        self.mod_menu.as_ref()?.look.painter.as_deref()
    }

    /// 自己画的界面里正在打字的输入框。
    pub(super) fn mod_menu_typing(&self) -> Option<[f32; 4]> {
        self.painter()?.typing().map(|r| r.map(|v| v as f32))
    }

    /// 输入法正在拼的字给自己画的界面。返回它在不在打字。
    pub fn mod_menu_preedit(&self, t: &str) -> bool {
        let p = self.painter().filter(|p| p.typing().is_some());
        p.inspect(|p| p.preedit(t)).is_some()
    }

    /// 自己画的界面关上了。
    pub(super) fn close_mod_menu(&self) {
        if let Some(p) = self.mod_menu.as_ref().and_then(|m| m.look.painter.as_ref()) {
            p.close();
        }
    }

    /// 画背景和两行标题（`AbstractContainerScreen.extractBackground`、`extractLabels`）；自己画的交给它。
    pub(super) fn draw_mod_menu(&self, gui: &mut Gui, cv: &mut Canvas, inv: &Inventory) {
        let Some(m) = &self.mod_menu else { return };
        let look = &m.look;
        if let Some(p) = &look.painter {
            if let (Some(b), Some(at)) = (&m.seen, self.mod_menu_at()) {
                p.see(at, &MenuView { left: self.left as i32, top: self.top as i32, items: &b.items, extra: &b.extra }, &inv.items);
            }
            if let Some(Menu::Entity(entity, _)) = self.menu {
                let inputs = &inv.craft[..m.ty.inputs()];
                let title = self.mod_menu_title(gui);
                p.see_entity(&EntityMenuView { entity, extra: &self.c.payload, inputs, result: self.c.result, title: &title, left: self.left as i32, top: self.top as i32 }, &inv.items);
            }
            if let Some(Menu::Block(pos, ..)) = self.menu {
                let inputs = &inv.craft[..m.ty.inputs()];
                p.see_block(&BlockMenuView { pos, extra: &self.c.payload, inputs, maps: &m.maps, result: self.c.result, left: self.left as i32, top: self.top as i32 }, &inv.items);
            }
            let part = MenuPart::Below { mouse: (gui.mouse.0 as i32, gui.mouse.1 as i32), partial: gui.partial };
            return p.draw(&mut ModGfx::new(gui, cv), part);
        }
        let (l, t) = (self.left as i32, self.top as i32);
        let title = self.mod_menu_title(gui);
        let own = gui.tr("container.inventory");
        let hen = gui.hen.as_ref().map(|h| h.2);
        let mut g = ModGfx::new(gui, cv);
        g.blit(&look.texture, l, t, 0.0, 0.0, look.size.0, look.size.1, look.texture_size.0, look.texture_size.1, 0xFFFF_FFFF);
        let x = if look.title_centered { (look.size.0 - g.text_width(&title)) / 2 } else { look.title.0 };
        g.text(&title, l + x, t + look.title.1, look.label_color, false);
        g.text(&own, l + look.inventory_label.0, t + look.inventory_label.1, look.label_color, false);
        if let (Some(f), Some(b)) = (look.labels, &m.seen) {
            f(&mut g, &MenuView { left: l, top: t, items: &b.items, extra: &b.extra });
        }
        drop(g);
        if self.mod_portrait().is_some()
            && let Some(e) = &look.entity
            && let Some(r) = hen
        {
            let [x, y, w, h] = e.at.map(|v| v as f32);
            cv.blit(r, self.left + x, self.top + y, w, h);
        }
    }
}
