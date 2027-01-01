//! 厨锅的界面（CookingPotScreen）：火苗、进度箭头、碗上的提示。配方书没做。

use modapi::client::GuiGraphics;
use modapi::client::menu::{MenuPainter, MenuPart, MenuView};
use modapi::{IVec3, Slot, Stack};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::kitchen::Pot;

const ART: &str = "farmersdelight:textures/gui/cooking_pot.png";
const WHITE: u32 = 0xFFFF_FFFF;
const TEXT: u32 = 0xFF40_4040;
const GRAY: u32 = 0xFFAA_AAAA;
/// 火苗、箭头、盛好的饭：x、y、宽、高。
const HEAT: [i32; 4] = [47, 55, 17, 15];
const ARROW: [i32; 4] = [89, 25, 24, 17];
const MEAL: [i32; 4] = [124, 26, 16, 16];

#[derive(Default)]
struct Seen {
    left: i32,
    top: i32,
    mouse: (i32, i32),
    pot: Pot,
    meal: Slot,
}

#[derive(Default)]
pub struct Painter(Mutex<Seen>);

impl Painter {
    fn lock(&self) -> MutexGuard<'_, Seen> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Seen {
    fn over(&self, [x, y, w, h]: [i32; 4]) -> bool {
        let (mx, my) = (self.mouse.0 - self.left - x, self.mouse.1 - self.top - y);
        (0..w).contains(&mx) && (0..h).contains(&my)
    }

    fn below(&self, g: &mut dyn GuiGraphics) {
        let (x, y) = (self.left, self.top);
        g.blit(ART, x, y, 0.0, 0.0, 176, 166, 256, 256, WHITE);
        if self.pot.hot {
            g.blit(ART, x + HEAT[0], y + HEAT[1], 176.0, 0.0, HEAT[2], HEAT[3], 256, 256, WHITE);
        }
        let done = if self.pot.need > 0 { self.pot.time as i32 * 24 / self.pot.need as i32 } else { 0 };
        g.blit(ART, x + ARROW[0], y + ARROW[1], 176.0, 15.0, done + 1, ARROW[3], 256, 256, WHITE);
    }

    fn above(&self, g: &mut dyn GuiGraphics) {
        let title = g.translate("container.farmersdelight.cooking_pot", &[]);
        g.text(&title, self.left + 28, self.top + 6, TEXT, false);
        let bag = g.translate("container.inventory", &[]);
        g.text(&bag, self.left + 8, self.top + 72, TEXT, false);
        let (mx, my) = self.mouse;
        if self.over(HEAT) {
            let line = g.translate(if self.pot.hot { "container.farmersdelight.cooking_pot.heated" } else { "container.farmersdelight.cooking_pot.not_heated" }, &[]);
            g.tooltip(&[(line, WHITE)], mx, my);
        }
        if let Some(meal) = self.meal.clone().filter(|_| self.over(MEAL)) {
            let mut lines = vec![(g.item_name(&meal), WHITE)];
            if let Some(bowl) = Stack::named(&self.pot.vessel, 1) {
                let bowl = g.item_name(&bowl);
                lines.push((g.translate("container.farmersdelight.cooking_pot.served_on", &[&bowl]), GRAY));
            }
            g.tooltip(&lines, mx, my);
        }
    }
}

impl MenuPainter for Painter {
    fn open(&self) -> Option<(i32, i32)> {
        *self.lock() = Seen::default();
        Some((176, 166))
    }

    fn see(&self, _: IVec3, view: &MenuView, _: &[Slot]) {
        let mut s = self.lock();
        (s.left, s.top) = (view.left, view.top);
        s.pot = view.data::<Pot>().cloned().unwrap_or_default();
        s.meal = view.items.get(6).cloned().flatten();
    }

    fn draw(&self, g: &mut dyn GuiGraphics, part: MenuPart) {
        let mut s = self.lock();
        match part {
            MenuPart::Below { mouse, .. } => {
                s.mouse = mouse;
                s.below(g);
            }
            MenuPart::Above => s.above(g),
        }
    }

    fn close(&self) {}
}
