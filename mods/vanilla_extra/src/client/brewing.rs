//! 酿造台的界面（openspec 变更 vanilla-extra-brewing，design.md D6）。
//!
//! 照抄原版 26.3 net/minecraft/client/gui/screens/inventory/BrewingStandScreen.java

use crate::brewing::Stand;
use modapi::client::GuiGraphics;
use modapi::client::menu::{MenuScreen, MenuScreenRegistrar, MenuView};
use modapi::{MenuKey, Registrar};

/// 气泡的几档高度（`BUBBLELENGTHS`）。
const BUBBLES: [i32; 7] = [29, 24, 20, 16, 11, 6, 0];

/// 燃料条多长：0 到 18。
pub fn fuel_length(fuel: i32, total: i32) -> i32 {
    if total > 0 { ((18 * fuel.clamp(0, total)) as u32).div_ceil(total as u32) as i32 } else { 0 }
}

/// 箭头多长：0 到 28。
pub fn progress(left: i32, total: i32) -> i32 {
    if left > 0 && total > 0 { (28.0 * (1.0 - left as f32 / total as f32)) as i32 } else { 0 }
}

/// 背景和两行标题由引擎画，空格子的图标在菜单里（`MenuSlot::no_item_icon`），这里画其余的（`extractBackground`）。
fn labels(g: &mut dyn GuiGraphics, view: &MenuView) {
    // 一张 `sprites/<name>` 里从第 v 行起 w×h 的一块，画在界面里的 (x, y)；`size` 是整张多大
    let mut part = |name: &str, size: (i32, i32), [x, y]: [i32; 2], v: i32, [w, h]: [i32; 2]| {
        if w > 0 && h > 0 {
            g.blit(&format!("minecraft:textures/gui/sprites/container/{name}.png"), view.left + x, view.top + y, 0.0, v as f32, w, h, size.0, size.1, 0xFFFF_FFFF);
        }
    };
    let Some(s) = view.data::<Stand>() else { return };
    part("brewing_stand/fuel_length", (18, 4), [60, 44], 0, [fuel_length(s.fuel, s.total_fuel), 4]);
    if s.brew_time > 0 && s.total_brew_time > 0 {
        part("brewing_stand/brew_progress", (9, 28), [97, 16], 0, [9, progress(s.brew_time, s.total_brew_time)]);
        let h = BUBBLES[(s.brew_time / 2 % 7) as usize];
        part("brewing_stand/bubbles", (12, 29), [63, 14 + 29 - h], 29 - h, [12, h]);
    }
}

pub fn register(r: &mut Registrar, menu: MenuKey) {
    r.menu_screen(menu, MenuScreen::new("minecraft:textures/gui/container/brewing_stand.png").centered_title().extract_labels(labels));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_and_arrow_round_like_vanilla() {
        // Mth.positiveCeilDiv(18 × 次数, 20)
        assert_eq!([0, 1, 2, 10, 19, 20].map(|n| fuel_length(n, 20)), [0, 1, 2, 9, 18, 18]);
        assert_eq!((fuel_length(5, 0), fuel_length(30, 20)), (0, 18));
        assert_eq!([400, 386, 385, 200, 1, 0].map(|n| progress(n, 400)), [0, 0, 1, 14, 27, 0]);
    }
}
