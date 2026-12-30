//! 制图台的界面。
//!
//! 照抄原版 26.3 net/minecraft/client/gui/screens/inventory/CartographyTableScreen.java
//! 改动：写成本项目的 `MenuPainter`；贴图运行时从官方 jar 读。

use modapi::client::menu::{BlockMenuView, MenuPainter, MenuPart, MenuScreen, MenuScreenRegistrar};
use modapi::client::{GuiGraphics, MapData};
use modapi::{MAX_MAP_SCALE, MenuKey, Registrar, Slot, map_id};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const BACKGROUND: &str = "minecraft:textures/gui/container/cartography_table.png";
const ERROR: &str = "minecraft:container/cartography_table/error";
const SCALED_MAP: &str = "minecraft:container/cartography_table/scaled_map";
const DUPLICATED_MAP: &str = "minecraft:container/cartography_table/duplicated_map";
const MAP: &str = "minecraft:container/cartography_table/map";
const LOCKED: &str = "minecraft:container/cartography_table/locked";
const WHITE: u32 = 0xFFFF_FFFF;
const TEXT: u32 = 0xFF40_4040;

#[derive(Default)]
struct Seen {
    left: i32,
    top: i32,
    map: Slot,
    material: Slot,
    data: Option<Arc<dyn MapData>>,
}

#[derive(Default)]
struct Painter(Mutex<Seen>);

impl Painter {
    fn lock(&self) -> MutexGuard<'_, Seen> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Seen {
    fn below(&self, g: &mut dyn GuiGraphics) {
        let (x, y) = (self.left, self.top);
        g.blit(BACKGROUND, x, y, 0.0, 0.0, 176, 166, 256, 256, WHITE);
        let has = |name: &str| self.material.clone().is_some_and(|s| s.name() == name);
        let (duplicating, scaling, locking) = (has("map"), has("paper"), has("glass_pane"));
        let mut locked = false;
        if let (Some(map), Some(data)) = (self.map.clone(), &self.data) {
            locked = data.locked();
            // 物品标签 `extendable_maps`
            let full = scaling && (map.name() != "filled_map" || data.scale() >= MAX_MAP_SCALE);
            if locked && (scaling || locking) || full {
                g.blit_sprite(ERROR, x + 35, y + 31, 28, 21, WHITE);
            }
            locked |= full;
        }
        // extractResultingMap
        if scaling && !locked {
            g.blit_sprite(SCALED_MAP, x + 67, y + 13, 66, 66, WHITE);
            self.picture(g, x + 85, y + 31, 0.226);
        } else if duplicating {
            g.blit_sprite(DUPLICATED_MAP, x + 67 + 16, y + 13, 50, 66, WHITE);
            self.picture(g, x + 86, y + 16, 0.34);
            g.blit_sprite(DUPLICATED_MAP, x + 67, y + 13 + 16, 50, 66, WHITE);
            self.picture(g, x + 70, y + 32, 0.34);
        } else {
            g.blit_sprite(MAP, x + 67, y + 13, 66, 66, WHITE);
            self.picture(g, x + 71, y + 17, 0.45);
            if locking {
                g.blit_sprite(LOCKED, x + 118, y + 60, 10, 14, WHITE);
            }
        }
    }

    fn picture(&self, g: &mut dyn GuiGraphics, x: i32, y: i32, scale: f32) {
        let (Some(map), Some(data)) = (self.map.clone(), &self.data) else { return };
        g.push_pose();
        g.pose_translate(x as f32, y as f32);
        g.pose_scale(scale, scale);
        g.framed_map(map_id(map.tag), &**data);
        g.pop_pose();
    }

    /// 标题比平常高 2（`titleLabelY -= 2`）。
    fn above(&self, g: &mut dyn GuiGraphics) {
        let title = g.translate("container.cartography_table", &[]);
        g.text(&title, self.left + 8, self.top + 4, TEXT, false);
        let own = g.translate("container.inventory", &[]);
        g.text(&own, self.left + 8, self.top + 72, TEXT, false);
    }
}

impl MenuPainter for Painter {
    fn open(&self) -> Option<(i32, i32)> {
        *self.lock() = Seen::default();
        Some((176, 166))
    }

    fn see_block(&self, view: &BlockMenuView, _: &[Slot]) {
        *self.lock() = Seen { left: view.left, top: view.top, map: view.inputs[0].clone(), material: view.inputs[1].clone(), data: view.maps.first().cloned().flatten() };
    }

    fn draw(&self, g: &mut dyn GuiGraphics, part: MenuPart) {
        let s = self.lock();
        match part {
            MenuPart::Below { .. } => s.below(g),
            MenuPart::Above => s.above(g),
        }
    }

    fn close(&self) {
        *self.lock() = Seen::default();
    }
}

pub fn register(r: &mut Registrar, menu: MenuKey) {
    r.menu_screen(menu, MenuScreen::painted(Arc::new(Painter::default())));
}
