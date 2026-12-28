//! HUDOverlays：滋养时饥饿条镀金（要拿饱和回血时换一种），舒适时心上扫过一道光。

use modapi::client::gui_layer::{GuiLayers, LayerAt};
use modapi::client::{FOOD_LEVEL, GuiGraphics, LayerCtx, PLAYER_HEALTH};
use modapi::{Effect, Registrar};

use crate::table::effect;

const ICONS: &str = "farmersdelight:textures/gui/fd_icons.png";

fn icon(g: &mut dyn GuiGraphics, x: i32, y: i32, u: i32, v: i32, w: i32) {
    g.blit(ICONS, x, y, u as f32, v as f32, w, 9, 256, 256, 0xFFFF_FFFF);
}

/// 状态条抖的那几下：按界面的刻数定，同一刻画几次都一样。
fn shaker(tick: u32) -> impl FnMut(u32) -> i32 {
    let mut r = tick as u64 * 312_871;
    move |n| {
        r = r.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((r >> 33) % n as u64) as i32
    }
}

fn nourishment(g: &mut dyn GuiGraphics, c: &mut LayerCtx) {
    let p = c.player;
    if !p.can_hurt() || !effect("farmersdelight:nourishment").is_some_and(|e| p.has_effect(e)) {
        return;
    }
    // 饥饿条自己已经把右边垫高了一行
    let (right, base) = (g.gui_width() / 2 + 91, g.gui_height() - c.right_height + 10);
    let heal = if p.natural_regeneration() && p.health() < p.max_health() && p.saturation() > 0.0 { 18 } else { 0 };
    let mut jig = shaker(c.gui_ticks);
    for j in 0..10 {
        let mut y = base;
        if p.saturation() <= 0.0 && c.gui_ticks.is_multiple_of(p.food_level().max(0) as u32 * 3 + 1) {
            y += jig(3) - 1;
        }
        let x = right - j * 8 - 9;
        icon(g, x, y, 0, 0, 9);
        match p.food_level() - j * 2 {
            2.. => icon(g, x, y, 18 + heal, 0, 9),
            1 => icon(g, x, y, 9 + heal, 0, 9),
            _ => {}
        }
    }
}

fn comfort(g: &mut dyn GuiGraphics, c: &mut LayerCtx, top: i32) {
    let p = c.player;
    let hurt = p.health() < p.max_health();
    if !p.can_hurt() || !hurt || p.saturation() > 0.0 || p.has_effect(Effect::Regeneration) || !effect("farmersdelight:comfort").is_some_and(|e| p.has_effect(e)) {
        return;
    }
    let left = g.gui_width() / 2 - 91;
    let sheen = c.gui_ticks as i32 % 50;
    let even = sheen % 2 == 0;
    let mut jig = shaker(c.gui_ticks);
    for i in 0..(p.max_health() / 2.0).ceil().min(10.0) as i32 {
        let x = left + i * 8;
        let y = top + if p.health().ceil() <= 4.0 { jig(2) } else { 0 };
        if i == sheen / 2 {
            icon(g, x, y, 0, 9, if even { 5 } else { 9 });
        }
        if i + 1 == sheen / 2 && even {
            icon(g, x + 5, y, 5, 9, 4);
        }
    }
}

pub fn register(r: &mut Registrar) {
    r.add_gui_layer(LayerAt::Above(FOOD_LEVEL), "farmersdelight:nourishment", nourishment);
    // 心在最下面一行，不管上面还摞着几行
    r.add_gui_layer(LayerAt::Above(PLAYER_HEALTH), "farmersdelight:comfort", |g, c| {
        let top = g.gui_height() - 39;
        comfort(g, c, top);
    });
}
