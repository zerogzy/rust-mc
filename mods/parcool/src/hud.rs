//! 体力条（LightStaminaHUD.java）：饥饿条上面的 10 格，从右往左；体力不变 2 秒就不画。

use crate::action::Parkour;
use modapi::client::{GuiGraphics, LayerCtx, LocalPlayer};

pub const TEXTURE: &str = "parcool:textures/gui/stamina_bar.png";
const WHITE: u32 = 0xFFFF_FFFF;

#[derive(Default)]
pub struct Stamina {
    tick: u32,
    last_changed: u32,
    last_sign: i32,
    sign: i32,
    changing: u32,
    jitter: i32,
    just_max: bool,
    status: Option<f32>,
    old: i32,
    seed: u32,
}

fn parkour(p: &dyn LocalPlayer) -> Option<&Parkour> {
    p.extension()?.as_any().downcast_ref()
}

impl Stamina {
    /// 0 到 1。
    fn random(&mut self) -> f32 {
        // xorshift32
        let mut x = self.seed | 1;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x >> 8) as f32 / (1 << 24) as f32
    }

    /// LightStaminaHUD.onTick。
    pub fn tick(&mut self, p: &dyn LocalPlayer) {
        let Some(pk) = parkour(p) else { return };
        let st = pk.stamina;
        self.tick += 1;
        self.sign = (st.value - self.old).signum();
        if self.sign != self.last_sign {
            (self.last_sign, self.changing) = (self.sign, 0);
        } else {
            self.changing += 1;
        }
        self.jitter = if self.random() < 0.2 { self.jitter + if self.random() < 0.5 { 1 } else { -1 } } else { 0 };
        if st.value != self.old || st.exhausted {
            self.last_changed = self.tick;
        }
        self.just_max = self.old < st.value && st.value == st.max;
        self.status = pk.status();
        self.old = st.value;
    }

    /// LightStaminaHUD.render。
    pub fn draw(&self, g: &mut dyn GuiGraphics, ctx: &mut LayerCtx) {
        let Some(pk) = parkour(ctx.player).filter(|_| ctx.player.can_hurt()) else { return };
        if self.status.is_none() && self.tick - self.last_changed > 40 {
            return;
        }
        let st = pk.stamina;
        let (right, y) = (g.gui_width() / 2 + 91, g.gui_height() - ctx.right_height);
        let scale = (st.value as f32 / st.max as f32).clamp(0.0, 1.0) * 10.0;
        let status = self.status.map_or(0.0, |v| v * 10.0);
        for i in 0..10 {
            let fi = i as f32;
            let mut u = if st.exhausted {
                27.0
            } else if status > fi + 0.9 {
                90.0
            } else {
                0.0
            };
            if self.just_max {
                u = 81.0;
            } else if scale < fi {
                u += 18.0;
            } else if scale < fi + 0.5 {
                u += 9.0;
            }
            let dy = if self.just_max {
                -1
            } else if self.sign == 1 {
                if self.changing & 31 == i as u32 { -1 } else { 0 }
            } else if fi + 1.0 > scale && scale > fi && self.sign == -1 {
                self.jitter
            } else {
                0
            };
            g.blit(TEXTURE, right - i * 8 - 9, y + dy, u, 119.0, 9, 9, 128, 128, WHITE);
        }
        ctx.right_height += 10;
    }
}
