//! ShakerOverlay：摇雪克杯时准星下的进度条（图标往右走，每刻 1.5 像素）；指着雪克杯方块时列出里面的料（有颜色的画成那色的菱形）。

use modapi::client::{GuiGraphics, LocalPlayer};

use super::ui::{Pen, Tex};
use crate::shaker::{COLOR_RGB, Mix, SLOTS, color_of};
use crate::table::own;

const BAR: Tex = Tex("kaleidoscope_tavern:textures/gui/shaker.png", 256, 256);
const GEM: Tex = Tex("kaleidoscope_tavern:textures/gui/rhombus.png", 16, 16);
const WHITE: u32 = 0xFFFF_FFFF;

pub fn draw(g: &mut dyn GuiGraphics, p: &dyn LocalPlayer, pt: f32, aimed: Option<&Mix>) {
    let shaking = p.using_item().filter(|(off, _)| (if *off { p.off_hand() } else { p.main_hand() }).is_some_and(|s| own(&s) == Some("shaker")));
    if shaking.is_none() && aimed.is_none() {
        return;
    }
    let pen = Pen::new(g);
    let (gui, mut cv) = pen.split((0.0, 0.0));
    let (cx, cy) = ((gui.size.0 / 2.0).floor(), (gui.size.1 / 2.0).floor());
    if let Some((_, t)) = shaking {
        cv.blit(BAR, cx - 91.0, cy + 32.0, 181.0, 17.0, 0.0, 0.0, WHITE);
        cv.blit(BAR, cx - 91.0 + ((t as f32 + pt) * 1.5).round(), cy + 26.0, 11.0, 13.0, 181.0, 0.0, WHITE);
    }
    let Some(m) = aimed else { return };
    let mut x = cx - 28.0;
    for s in m.slots()[..SLOTS].iter().flatten() {
        match color_of(s) {
            None => gui.item(&mut cv, s.clone(), x, cy + 26.0),
            Some(c) => cv.blit(GEM, x, cy + 32.0, 16.0, 16.0, 0.0, 0.0, 0xFF00_0000 | COLOR_RGB[c as usize]),
        }
        x += 20.0;
    }
}
