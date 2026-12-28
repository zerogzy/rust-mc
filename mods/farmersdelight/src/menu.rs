//! 厨锅的菜单（CookingPotMenu）：0..6 原料，6 盛好的饭（只看），7 容器，8 出口。

use modapi::client::menu::{MenuScreen, MenuScreenRegistrar};
use modapi::{MenuKey, MenuSlot, MenuType, MoveTo, Registrar, Stack, item_tag};
use std::sync::Arc;

use crate::client::panel::Painter;

/// 打开界面要的句柄。
#[derive(Clone, Copy)]
pub struct Menus {
    pub pot: MenuKey,
}

/// 自己的格子后面是背包 27 格、快捷栏 9 格。
fn quick_move(i: usize, s: &Stack) -> Vec<MoveTo> {
    const INV: usize = 9;
    const END: usize = INV + 36;
    if i < INV {
        // 成品从快捷栏往回放
        return vec![MoveTo::new(INV, END, i == 8)];
    }
    if item_tag(s, "farmersdelight:serving_containers") || matches!(s.name(), "bowl" | "glass_bottle") {
        return vec![MoveTo::new(7, 8, false), MoveTo::new(0, 6, false)];
    }
    vec![MoveTo::new(0, 6, false)]
}

pub fn register(r: &mut Registrar) -> Menus {
    let mut slots: Vec<MenuSlot> = (0..6).map(|i| MenuSlot::container(i, 30 + i as i16 % 3 * 18, 17 + i as i16 / 3 * 18)).collect();
    slots.push(MenuSlot::container(6, 124, 26).display_only());
    slots.push(MenuSlot::container(7, 92, 55));
    slots.push(MenuSlot::container(8, 124, 55).may_place(|_| false));
    let pot = r.menu_type("cooking_pot", MenuType::new(slots, quick_move).standard_inventory_slots(8, 84));
    r.menu_screen(pot, MenuScreen::painted(Arc::new(Painter::default())));
    Menus { pot }
}
