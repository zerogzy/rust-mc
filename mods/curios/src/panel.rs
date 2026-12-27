//! 物品栏左边的面板（`CuriosScreen`）：背板、格子怎么排、小圆点、开关按钮、提示。

use crate::COUNT;
use modapi::client::key::KeyInput;
use modapi::client::side_panel::{PanelAction, PanelView, SidePanel};
use modapi::client::{GuiGraphics, KeyMapping};
use modapi::{ExtraSlots, SlotTable};

const WHITE: u32 = u32::MAX;
const BACKGROUND: &str = "curios:textures/gui/curios/inventory.png";

/// `CuriosMenu.setPage`：每列最多 8 格，列数 = ⌈格数 / 8⌉，一行一行横着填；面板宽 14 + 18 × 列数。
const COLUMNS: i32 = COUNT.div_ceil(8) as i32;
const ROWS: i32 = COUNT.div_ceil(COLUMNS as usize) as i32;
/// 面板最左边。
const LEFT: i32 = -33 - (COLUMNS - 1) * 18;

pub struct Curios {
    pub key: KeyMapping,
}

/// 第 `k` 格右上角的小圆点（`RenderButton`）：显不显示。
fn eye(k: usize) -> [i32; 4] {
    let (x, y) = spot(k);
    [x + 12, y - 1, 8, 8]
}

fn spot(k: usize) -> (i32, i32) {
    let k = k as i32;
    (k % COLUMNS * 18 + 7 - (14 + 18 * COLUMNS), 8 + 18 * (k / COLUMNS))
}

/// 第 `k` 格的 id 冒号后面那段。
fn path(t: &SlotTable, k: usize) -> &'static str {
    t.slots().get(k).map_or("", |s| s.id.path())
}

fn background(g: &mut dyn GuiGraphics, x: i32, y: i32, u: i32, v: i32, w: i32, h: i32) {
    g.blit(BACKGROUND, x, y, u as f32, v as f32, w, h, 256, 256, WHITE);
}

impl SidePanel for Curios {
    fn button(&self, creative: bool) -> [i32; 4] {
        if creative { [75, 8, 10, 10] } else { [28, 10, 10, 10] }
    }

    fn render_button(&self, g: &mut dyn GuiGraphics, x: i32, y: i32, hovered: bool) {
        g.blit_sprite(if hovered { "curios:button_highlighted" } else { "curios:button" }, x, y, 10, 10, WHITE);
    }

    fn area(&self) -> [i32; 4] {
        [LEFT, 0, -LEFT, 14 + 18 * ROWS]
    }

    fn slot_at(&self, k: usize) -> (i32, i32) {
        spot(k)
    }

    /// 每列一块背板（第一列带左边框），一列的时候再盖一块右边框；然后每列的格子底。
    fn render(&self, g: &mut dyn GuiGraphics, v: &PanelView) {
        let n = 18 * ROWS;
        let mut x = v.left + LEFT;
        for c in 0..COLUMNS {
            let u = if c == 0 { 91 } else { 98 };
            let edge = (COLUMNS == 1).then_some((x + 7, 98));
            for (x, u) in [(x, u)].into_iter().chain(edge) {
                background(g, x, v.top, u, 0, 25, 7 + n);
                background(g, x, v.top + 7 + n, u, 159, 25, 7);
            }
            x += if c == 0 { 25 } else { 18 };
        }
        x -= COLUMNS * 18;
        for c in 0..COLUMNS {
            let h = 18 * (COUNT - c as usize).div_ceil(COLUMNS as usize) as i32;
            background(g, x, v.top + 7, 7, 7, 18, h);
            x += 18;
        }
    }

    fn render_slot_icon(&self, g: &mut dyn GuiGraphics, slots: &ExtraSlots, k: usize, x: i32, y: i32) {
        // 没写图标的格子用 Curios 默认的
        let name = match path(slots.table(), k) {
            p @ ("back" | "belt" | "charm") => p,
            _ => "curio",
        };
        g.blit(&format!("curios:textures/slot/empty_{name}_slot.png"), x, y, 0.0, 0.0, 16, 16, 16, 16, WHITE);
    }

    fn render_over(&self, g: &mut dyn GuiGraphics, v: &PanelView) {
        for (k, hidden) in v.slots.hidden.iter().enumerate() {
            let [x, y, w, h] = eye(k);
            background(g, v.left + x, v.top + y, if *hidden { 83 } else { 75 }, 0, w, h);
        }
    }

    fn tooltip(&self, g: &mut dyn GuiGraphics, v: &PanelView, slot: Option<usize>) -> Option<String> {
        if (0..v.slots.slots.len()).any(|k| v.over(eye(k))) {
            return Some(g.translate("gui.curios.toggle", &[]));
        }
        slot.map(|k| g.translate(&format!("curios.identifier.{}", path(v.slots.table(), k)), &[]))
    }

    fn mouse_pressed(&self, x: f32, y: f32) -> Option<PanelAction> {
        let on = |[ex, ey, w, h]: [i32; 4]| x >= ex as f32 && y >= ey as f32 && x < (ex + w) as f32 && y < (ey + h) as f32;
        (0..COUNT).find(|&k| on(eye(k))).map(PanelAction::ToggleVisible)
    }

    fn closes(&self, key: &KeyInput) -> bool {
        self.key.matches(key)
    }

    /// “栏位: …”。
    fn item_lines(&self, tr: &dyn Fn(&str) -> String, slots: &SlotTable, fits: &dyn Fn(usize) -> bool) -> Vec<(String, u32)> {
        let kinds = slots.slots().iter().enumerate().filter(|(k, s)| s.nth == 0 && fits(*k));
        let names: Vec<String> = kinds.map(|(_, s)| tr(&format!("curios.identifier.{}", s.id.path()))).collect();
        if names.is_empty() {
            return Vec::new();
        }
        vec![(format!("§6{} §e{}", tr("curios.tooltip.slot"), names.join(", ")), WHITE)]
    }
}
