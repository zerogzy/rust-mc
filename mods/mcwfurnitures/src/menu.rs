//! 菜单 `mcwfurnitures:example_chest` 和它的界面。
//
// 照抄 Macaw's Furniture 3.4.2（mc26.3 neoforge）的 FurnitureStorageContainer（格子、quickMoveStack）、
// FurnitureStorageScreeen（贴图、宽高、标题颜色）、ContainerInit（注册名）。
// 改动：菜单换成本项目的 MenuType 数据，界面换成 MenuScreen。
//
// jar 里前 27 格就是指向玩家物品栏第 0 到 26 格（和后面的背包、快捷栏重复），没有方块打开这种菜单；照原样搬。

use modapi::client::menu::{MenuScreen, MenuScreenRegistrar};
use modapi::{MenuSlot, MenuType, MoveTo, Registrar, Stack};

/// 注册名（`ContainerInit`）。
pub const EXAMPLE_CHEST: &str = "example_chest";
/// 界面贴图（`FurnitureStorageScreeen`）。
pub const TEXTURE: &str = "mcwfurnitures:textures/gui/generic_27.png";

/// 两行标题的颜色（`FurnitureStorageScreeen.extractLabels`）。透明度是 0，26.3 的 `GuiGraphicsExtractor.text` 不画，
/// 所以界面上没有标题；照原样。
const LABEL_COLOR: u32 = 4210752;

/// quickMoveStack：前 27 格 → moveItemStackTo(27, 63, true)，其余 → moveItemStackTo(0, 27, false)。
fn quick_move(index: usize, _stack: &Stack) -> Vec<MoveTo> {
    vec![if index < 27 { MoveTo::new(27, 63, true) } else { MoveTo::new(0, 27, false) }]
}

pub fn register(r: &mut Registrar) {
    let slots = (0..27u8).map(|k| MenuSlot::player(k, 8 + (k % 9) as i16 * 18, 18 + (k / 9) as i16 * 18)).collect();
    let key = r.menu_type(EXAMPLE_CHEST, MenuType::new(slots, quick_move).standard_inventory_slots(8, 84));
    r.menu_screen(key, MenuScreen::new(TEXTURE).label_color(LABEL_COLOR));
}
