//! 血条、饥饿、氧气、食物效果的图标，着火和冻住时盖在画面上的图（原版 Hud.extractPlayerHealth / extractFood / extractAirBubbles /
//! extractEffects、ScreenEffectRenderer）。

use super::Gui;
use super::canvas::Canvas;
use crate::game::drops::Rng;
use sim::player::Player;
use sim::vitals::{Effect, MAX_AIR, Vitals};

#[derive(Default)]
pub struct Meters {
    tick: u32,
    last: i32,
    /// 掉血时先留着原来的那几颗闪（displayHealth）。
    shown: i32,
    since: u32,
    blink: u32,
    bubble: i32,
    pk: Stamina,
}

/// ParCool 的 LightStaminaHUD（饥饿条上面那排体力）。
#[derive(Default)]
struct Stamina {
    last_changed: u32,
    last_sign: i32,
    sign: i32,
    changing: u32,
    jitter: f32,
    just_max: bool,
    status: Option<f32>,
    old: i32,
}

/// Hud.getCurrentAirSupplyBubble。
fn bubbles(air: i32, offset: i32) -> i32 {
    ((air + offset) as f32 * 10.0 / MAX_AIR as f32).ceil() as i32
}

/// 氧气条：(满的, 正在破的, 空的)。
fn air(air: i32, under: bool) -> (i32, i32, i32) {
    (bubbles(air, -2), bubbles(air, 0), 10 - bubbles(air, (air != 0 && under) as i32))
}

impl Meters {
    /// LightStaminaHUD.onTick。
    fn stamina_tick(&mut self, p: &Player) {
        let s = &mut self.pk;
        let st = p.pk.stamina;
        s.sign = (st.value - s.old).signum();
        if s.sign != s.last_sign {
            (s.last_sign, s.changing) = (s.sign, 0);
        } else {
            s.changing += 1;
        }
        let mut r = Rng::new(self.tick as u64 * 0x9E37_79B9 + 7);
        s.jitter = if r.f() < 0.2 { s.jitter + if r.f() < 0.5 { 1.0 } else { -1.0 } } else { 0.0 };
        if st.value != s.old || st.exhausted {
            s.last_changed = self.tick;
        }
        s.just_max = s.old < st.value && st.value == st.max;
        s.status = p.pk.status();
        s.old = st.value;
    }

    /// 每刻一次。返回气泡破掉的声音 (音量, 音调)。
    pub fn tick(&mut self, p: &Player) -> Option<(f32, f32)> {
        let v = &p.vitals;
        self.tick += 1;
        let now = v.health.ceil() as i32;
        if now != self.last && v.cooldown > 0 {
            self.since = self.tick;
            self.blink = self.tick + if now < self.last { 20 } else { 10 };
        }
        if self.tick - self.since > 20 {
            self.shown = now;
            self.since = self.tick;
        }
        self.last = now;
        if p.mortal() {
            self.stamina_tick(p);
        }
        if !p.eye_water {
            self.bubble = 0;
            return None;
        }
        let (full, popping, empty) = air(v.air.clamp(0, MAX_AIR), true);
        if full == popping || self.bubble == popping || popping == 0 || !p.mortal() {
            return None;
        }
        self.bubble = popping;
        Some((0.5 + 0.1 * (empty - 2).max(0) as f32, 1.0 + 0.1 * (empty - 4).max(0) as f32))
    }
}

impl Gui {
    /// 盖在世界上、HUD 下面的：世界边界的红边、着火、冻住。隐藏界面时冰霜不画（原版在 `Hud` 的相机叠加里），火照画（原版在
    /// `ScreenEffectRenderer` 里，不看隐藏）。
    pub fn screen_effects(&mut self, cv: &mut Canvas, p: &Player, first_person: bool, hidden: bool) {
        let (w, h) = self.size;
        // 快到世界边界时四周发红（`Hud.extractVignette` 里红的那部分；原版的暗角引擎没有画）
        let red = p.border.warning(p.border.bounds().distance(p.pos.x, p.pos.z)).clamp(0.0, 1.0);
        if red > 0.0
            && !hidden
            && let Some(r) = self.tex("misc/vignette")
        {
            cv.blit_c(r, 0.0, 0.0, w, h, ((red * 255.0) as u32) << 24 | 0xFF_0000);
        }
        if p.vitals.frozen > 0
            && first_person
            && !hidden
            && let Some(r) = self.tex("misc/powder_snow_outline")
        {
            cv.blit_c(r, 0.0, 0.0, w, h, ((p.vitals.frost() * 255.0) as u32) << 24 | 0xFF_FFFF);
        }
        if p.vitals.fire > 0
            && first_person
            && let Some(r) = self.tex("block/fire_1")
        {
            // 眼前 0.5 处两片 1×1 的火，左右错开 0.24、往下 0.3；视野竖直 70°
            let frames = (r.h / r.w).max(1);
            let v = (self.meters.tick % frames * r.w) as f32;
            let k = h / 2.0 / (35f32.to_radians().tan() * 0.5);
            for side in [0.24, -0.24] {
                let (x, y) = (w / 2.0 + (side - 0.5) * k, h / 2.0 - 0.2 * k);
                cv.blit_sub(r, x + k, y, -k, k, 0.0, v, r.w as f32, r.w as f32, 0xE5FF_FFFF);
            }
        }
    }

    /// 血、饥饿、氧气、效果（没有模组层时的画法；有 HUD 层顺序表的入口是 `hudlayers.rs` 的 `draw_hud_layers`，分段和这里一样）。
    pub fn draw_meters(&mut self, cv: &mut Canvas, p: &Player) {
        if !self.meters_front(cv, p) {
            return;
        }
        let mut rng = self.meters_rng();
        self.meters_health(cv, p, &mut rng);
        self.meters_food(cv, p, &mut rng);
        self.meters_back(cv, p, &mut rng);
    }

    /// 前段：效果图标。返回玩家会不会受伤（不会时血条、饥饿条、后段都不画）。
    pub(super) fn meters_front(&mut self, cv: &mut Canvas, p: &Player) -> bool {
        self.draw_effects(cv, &p.vitals);
        p.mortal()
    }

    /// 界面的刻数（照 `Gui.getGuiTicks`）。
    pub(super) fn meters_tick(&self) -> u32 {
        self.meters.tick
    }

    /// 血条和饥饿条共用的随机数序列（Hud 每帧 `random.setSeed(tickCount * 312871)`），先丢掉 3 个。
    pub(super) fn meters_rng(&self) -> Rng {
        let mut rng = Rng::new(self.meters.tick as u64 * 312_871 + 1);
        for _ in 0..3 {
            rng.f();
        }
        rng
    }

    /// 血条（Hud.extractPlayerHealth）。返回左边一摞加的高度：(行数 − 1) × 行高 + 10。
    pub(super) fn meters_health(&mut self, cv: &mut Canvas, p: &Player, rng: &mut Rng) -> i32 {
        let v = &p.vitals;
        let cx = (self.size.0 / 2.0).floor();
        let (left, base) = (cx - 91.0, self.size.1 - 39.0);
        let m = &self.meters;
        let (tick, shown) = (m.tick, m.shown);
        let blink = m.blink > tick && (m.blink - tick) / 3 % 2 == 1;
        let now = v.health.ceil() as i32;
        let extra = v.absorption.ceil() as i32;
        // 龙血加了上限：多出来的空心接着往上一行排（Gui.renderHearts 的 maxHealth）
        let cap = (v.max_health() / 2.0).ceil() as i32;
        let rows = ((cap * 2 + extra) as f32 / 20.0).ceil();
        let row = (10.0 - (rows - 2.0)).max(3.0);
        // 再生时一颗一颗往上跳
        let jump = if v.has(Effect::Regeneration) { (tick % 25) as i32 } else { -1 };
        let kind = if v.has(Effect::Poison) { "poisoned_" } else if v.frost() >= 1.0 { "frozen_" } else { "" };
        for i in (0..cap + (extra + 1) / 2).rev() {
            let x = left + (i % 10) as f32 * 8.0;
            let mut y = base - (i / 10) as f32 * row;
            if now + extra <= 4 {
                y += (rng.f() * 2.0).floor();
            }
            if i < cap && i == jump {
                y -= 2.0;
            }
            let mut heart = |g: &mut Gui, name: String| {
                if let Some(r) = g.sprite(&format!("hud/heart/{name}")) {
                    cv.blit(r, x, y, 9.0, 9.0);
                }
            };
            let half = |n: i32, of: i32| if n + 1 == of { "half" } else { "full" };
            let n = i * 2;
            heart(self, if blink { "container_blinking".into() } else { "container".into() });
            if i >= cap {
                if n - cap * 2 < extra {
                    heart(self, format!("absorbing_{}", half(n - cap * 2, extra)));
                }
                continue;
            }
            if blink && n < shown {
                heart(self, format!("{kind}{}_blinking", half(n, shown)));
            }
            if n < now {
                heart(self, format!("{kind}{}", half(n, now)));
            }
        }
        (rows as i32 - 1) * row as i32 + 10
    }

    /// 饥饿条（Hud.extractFood）。右边一摞加 10。
    pub(super) fn meters_food(&mut self, cv: &mut Canvas, p: &Player, rng: &mut Rng) {
        let v = &p.vitals;
        let cx = (self.size.0 / 2.0).floor();
        let (right, base) = (cx + 91.0, self.size.1 - 39.0);
        let tick = self.meters.tick;
        let tail = if v.has(Effect::Hunger) { "_hunger" } else { "" };
        for i in 0..10 {
            let mut y = base;
            if v.saturation <= 0.0 && tick % (v.food as u32 * 3 + 1) == 0 {
                y += (rng.f() * 3.0).floor() - 1.0;
            }
            let x = right - i as f32 * 8.0 - 9.0;
            let mut part = |g: &mut Gui, name: &str| {
                if let Some(r) = g.sprite(&format!("hud/food_{name}{tail}")) {
                    cv.blit(r, x, y, 9.0, 9.0);
                }
            };
            part(self, "empty");
            match (i * 2 + 1).cmp(&v.food) {
                std::cmp::Ordering::Less => part(self, "full"),
                std::cmp::Ordering::Equal => part(self, "half"),
                _ => {}
            }
        }
    }

    /// 后段：老模块的叠加（农夫乐事、ParCool 体力）、氧气。
    pub(super) fn meters_back(&mut self, cv: &mut Canvas, p: &Player, rng: &mut Rng) {
        let v = &p.vitals;
        let cx = (self.size.0 / 2.0).floor();
        let (left, right, base) = (cx - 91.0, cx + 91.0, self.size.1 - 39.0);
        let tick = self.meters.tick;
        let now = v.health.ceil() as i32;
        let jump = if v.has(Effect::Regeneration) { (tick % 25) as i32 } else { -1 };
        // 农夫乐事 HUDOverlays：滋养时饥饿条镀金（要拿饱和回血时换一种），舒适时心上扫过一道光
        let hurt = v.health < v.max_health();
        if let Some(r) = self.tex("fd/gui/fd_icons").filter(|_| v.has(Effect::Nourishment)) {
            let k = r.w as f32 / 256.0;
            let heal = if hurt && v.saturation > 0.0 { 18.0 } else { 0.0 };
            let mut jig = Rng::new(tick as u64 * 312_871);
            for j in 0..10 {
                let (x, mut y) = (right - j as f32 * 8.0 - 9.0, base);
                if v.saturation <= 0.0 && tick % (v.food as u32 * 3 + 1) == 0 {
                    y += (jig.f() * 3.0).floor() - 1.0;
                }
                cv.blit_sub(r, x, y, 9.0, 9.0, 0.0, 0.0, 9.0 * k, 9.0 * k, 0xFFFF_FFFF);
                let bar = v.food as f32 / 2.0 - j as f32;
                let u = if bar >= 1.0 { 18.0 } else if bar >= 0.5 { 9.0 } else { continue };
                cv.blit_sub(r, x, y, 9.0, 9.0, (u + heal) * k, 0.0, 9.0 * k, 9.0 * k, 0xFFFF_FFFF);
            }
        }
        if let Some(r) = self.tex("fd/gui/fd_icons").filter(|_| v.has(Effect::Comfort) && v.saturation <= 0.0 && hurt && !v.has(Effect::Regeneration)) {
            let k = r.w as f32 / 256.0;
            let sheen = tick % 50;
            let frame = sheen % 2;
            let mut jig = Rng::new(tick as u64 * 312_871);
            for i in 0..10u32 {
                let (x, mut y) = (left + i as f32 * 8.0, base);
                if now <= 4 {
                    y += (jig.f() * 2.0).floor();
                }
                if i as i32 == jump {
                    y -= 2.0;
                }
                if i == sheen / 2 {
                    let w = [5.0, 9.0][frame as usize];
                    cv.blit_sub(r, x, y, w, 9.0, 0.0, 9.0 * k, w * k, 9.0 * k, 0xFFFF_FFFF);
                }
                if i + 1 == sheen / 2 && frame == 0 {
                    cv.blit_sub(r, x + 5.0, y, 4.0, 9.0, 5.0 * k, 9.0 * k, 4.0 * k, 9.0 * k, 0xFFFF_FFFF);
                }
            }
        }
        // ParCool 体力（饥饿条上面，氧气再往上挪一行）
        let mut air_y = base - 10.0;
        if self.draw_stamina(cv, p, right, base - 10.0) {
            air_y -= 10.0;
        }
        // 氧气
        let a = v.air.clamp(0, MAX_AIR);
        if p.eye_water || a < MAX_AIR {
            let (full, popping, empty) = air(a, p.eye_water);
            for i in 1..=10 {
                let mut y = air_y;
                let name = if i <= full {
                    "air"
                } else if full != popping && i == popping && p.eye_water {
                    "air_bursting"
                } else if i > 10 - empty {
                    if empty == 10 && tick % 2 == 0 {
                        y += (rng.f() * 2.0).floor();
                    }
                    "air_empty"
                } else {
                    continue;
                };
                if let Some(r) = self.sprite(&format!("hud/{name}")) {
                    cv.blit(r, right - (i - 1) as f32 * 8.0 - 9.0, y, 9.0, 9.0);
                }
            }
        }
    }

    /// LightStaminaHUD.render：10 格，从右往左。画了返回 true。
    fn draw_stamina(&mut self, cv: &mut Canvas, p: &Player, right: f32, y: f32) -> bool {
        if self.meters.pk.status.is_none() && self.meters.tick - self.meters.pk.last_changed > 40 {
            return false;
        }
        let Some(r) = self.tex("parcool/stamina_bar") else { return false };
        let s = &self.meters.pk;
        let st = p.pk.stamina;
        let scale = (st.value as f32 / st.max as f32).clamp(0.0, 1.0) * 10.0;
        let status = s.status.map_or(0.0, |v| v * 10.0);
        for i in 0..10 {
            let fi = i as f32;
            let mut u = if st.exhausted {
                27.0
            } else if status > fi + 0.9 {
                90.0
            } else {
                0.0
            };
            if s.just_max {
                u = 81.0;
            } else if scale < fi {
                u += 18.0;
            } else if scale < fi + 0.5 {
                u += 9.0;
            }
            let dy = if s.just_max {
                -1.0
            } else if s.sign == 1 {
                if s.changing & 31 == i { -1.0 } else { 0.0 }
            } else if fi + 1.0 > scale && scale > fi && s.sign == -1 {
                s.jitter
            } else {
                0.0
            };
            let (ku, kv) = (r.w as f32 / 128.0, r.h as f32 / 128.0);
            cv.blit_sub(r, right - fi * 8.0 - 9.0, y + dy, 9.0, 9.0, u * ku, 119.0 * kv, 9.0 * ku, 9.0 * kv, 0xFFFF_FFFF);
        }
        true
    }

    /// 右上角的效果图标：好的一排，坏的在下面一排；快没了会闪。
    fn draw_effects(&mut self, cv: &mut Canvas, v: &Vitals) {
        let mut n = [0.0f32; 2];
        for &(e, left, _) in &v.effects {
            // 关了图标的不画、不占位置（MobEffectInstance.showIcon，mod-effects-particles D4）
            if !v.effect_flags(e).show_icon {
                continue;
            }
            let k = !e.beneficial() as usize;
            n[k] += 1.0;
            let (x, y) = (self.size.0 - 25.0 * n[k], 1.0 + 26.0 * k as f32);
            if let Some(r) = self.sprite("hud/effect_background") {
                cv.blit(r, x, y, 24.0, 24.0);
            }
            let mut a = 1.0;
            if left <= 200 {
                let t = left as f32;
                a = (t / 100.0).clamp(0.0, 0.5) + (t * std::f32::consts::PI / 5.0).cos() * ((10 - left / 20) as f32 / 40.0).clamp(0.0, 0.25);
            }
            if let Some(r) = self.tex(&e.icon()) {
                cv.blit_c(r, x + 3.0, y + 3.0, 18.0, 18.0, ((a.clamp(0.0, 1.0) * 255.0) as u32) << 24 | 0xFF_FFFF);
            }
        }
    }
}

/// 拆成分段之前的 `draw_meters`（原样，只在测试里编译）：对照测试拿它和分段以后的画法比绘制序列（mod-client-ui 4.2）。
#[cfg(test)]
impl Gui {
    /// 拆之前的原样。
    pub(super) fn draw_meters_before(&mut self, cv: &mut Canvas, p: &Player) {
        let v = &p.vitals;
        self.draw_effects(cv, v);
        if !p.mortal() {
            return;
        }
        let cx = (self.size.0 / 2.0).floor();
        let (left, right, base) = (cx - 91.0, cx + 91.0, self.size.1 - 39.0);
        let mut rng = Rng::new(self.meters.tick as u64 * 312_871 + 1);
        for _ in 0..3 {
            rng.f();
        }
        let m = &self.meters;
        let (tick, shown) = (m.tick, m.shown);
        let blink = m.blink > tick && (m.blink - tick) / 3 % 2 == 1;
        let now = v.health.ceil() as i32;
        let extra = v.absorption.ceil() as i32;
        // 龙血加了上限：多出来的空心接着往上一行排（Gui.renderHearts 的 maxHealth）
        let cap = (v.max_health() / 2.0).ceil() as i32;
        let rows = ((cap * 2 + extra) as f32 / 20.0).ceil();
        let row = (10.0 - (rows - 2.0)).max(3.0);
        // 再生时一颗一颗往上跳
        let jump = if v.has(Effect::Regeneration) { (tick % 25) as i32 } else { -1 };
        let kind = if v.has(Effect::Poison) { "poisoned_" } else if v.frost() >= 1.0 { "frozen_" } else { "" };
        for i in (0..cap + (extra + 1) / 2).rev() {
            let x = left + (i % 10) as f32 * 8.0;
            let mut y = base - (i / 10) as f32 * row;
            if now + extra <= 4 {
                y += (rng.f() * 2.0).floor();
            }
            if i < cap && i == jump {
                y -= 2.0;
            }
            let mut heart = |g: &mut Gui, name: String| {
                if let Some(r) = g.sprite(&format!("hud/heart/{name}")) {
                    cv.blit(r, x, y, 9.0, 9.0);
                }
            };
            let half = |n: i32, of: i32| if n + 1 == of { "half" } else { "full" };
            let n = i * 2;
            heart(self, if blink { "container_blinking".into() } else { "container".into() });
            if i >= cap {
                if n - cap * 2 < extra {
                    heart(self, format!("absorbing_{}", half(n - cap * 2, extra)));
                }
                continue;
            }
            if blink && n < shown {
                heart(self, format!("{kind}{}_blinking", half(n, shown)));
            }
            if n < now {
                heart(self, format!("{kind}{}", half(n, now)));
            }
        }
        // 饥饿
        let tail = if v.has(Effect::Hunger) { "_hunger" } else { "" };
        for i in 0..10 {
            let mut y = base;
            if v.saturation <= 0.0 && tick % (v.food as u32 * 3 + 1) == 0 {
                y += (rng.f() * 3.0).floor() - 1.0;
            }
            let x = right - i as f32 * 8.0 - 9.0;
            let mut part = |g: &mut Gui, name: &str| {
                if let Some(r) = g.sprite(&format!("hud/food_{name}{tail}")) {
                    cv.blit(r, x, y, 9.0, 9.0);
                }
            };
            part(self, "empty");
            match (i * 2 + 1).cmp(&v.food) {
                std::cmp::Ordering::Less => part(self, "full"),
                std::cmp::Ordering::Equal => part(self, "half"),
                _ => {}
            }
        }
        // 农夫乐事 HUDOverlays：滋养时饥饿条镀金（要拿饱和回血时换一种），舒适时心上扫过一道光
        let hurt = v.health < v.max_health();
        if let Some(r) = self.tex("fd/gui/fd_icons").filter(|_| v.has(Effect::Nourishment)) {
            let k = r.w as f32 / 256.0;
            let heal = if hurt && v.saturation > 0.0 { 18.0 } else { 0.0 };
            let mut jig = Rng::new(tick as u64 * 312_871);
            for j in 0..10 {
                let (x, mut y) = (right - j as f32 * 8.0 - 9.0, base);
                if v.saturation <= 0.0 && tick % (v.food as u32 * 3 + 1) == 0 {
                    y += (jig.f() * 3.0).floor() - 1.0;
                }
                cv.blit_sub(r, x, y, 9.0, 9.0, 0.0, 0.0, 9.0 * k, 9.0 * k, 0xFFFF_FFFF);
                let bar = v.food as f32 / 2.0 - j as f32;
                let u = if bar >= 1.0 { 18.0 } else if bar >= 0.5 { 9.0 } else { continue };
                cv.blit_sub(r, x, y, 9.0, 9.0, (u + heal) * k, 0.0, 9.0 * k, 9.0 * k, 0xFFFF_FFFF);
            }
        }
        if let Some(r) = self.tex("fd/gui/fd_icons").filter(|_| v.has(Effect::Comfort) && v.saturation <= 0.0 && hurt && !v.has(Effect::Regeneration)) {
            let k = r.w as f32 / 256.0;
            let sheen = tick % 50;
            let frame = sheen % 2;
            let mut jig = Rng::new(tick as u64 * 312_871);
            for i in 0..10u32 {
                let (x, mut y) = (left + i as f32 * 8.0, base);
                if now <= 4 {
                    y += (jig.f() * 2.0).floor();
                }
                if i as i32 == jump {
                    y -= 2.0;
                }
                if i == sheen / 2 {
                    let w = [5.0, 9.0][frame as usize];
                    cv.blit_sub(r, x, y, w, 9.0, 0.0, 9.0 * k, w * k, 9.0 * k, 0xFFFF_FFFF);
                }
                if i + 1 == sheen / 2 && frame == 0 {
                    cv.blit_sub(r, x + 5.0, y, 4.0, 9.0, 5.0 * k, 9.0 * k, 4.0 * k, 9.0 * k, 0xFFFF_FFFF);
                }
            }
        }
        // ParCool 体力（饥饿条上面，氧气再往上挪一行）
        let mut air_y = base - 10.0;
        if self.draw_stamina(cv, p, right, base - 10.0) {
            air_y -= 10.0;
        }
        // 氧气
        let a = v.air.clamp(0, MAX_AIR);
        if p.eye_water || a < MAX_AIR {
            let (full, popping, empty) = air(a, p.eye_water);
            for i in 1..=10 {
                let mut y = air_y;
                let name = if i <= full {
                    "air"
                } else if full != popping && i == popping && p.eye_water {
                    "air_bursting"
                } else if i > 10 - empty {
                    if empty == 10 && tick % 2 == 0 {
                        y += (rng.f() * 2.0).floor();
                    }
                    "air_empty"
                } else {
                    continue;
                };
                if let Some(r) = self.sprite(&format!("hud/{name}")) {
                    cv.blit(r, right - (i - 1) as f32 * 8.0 - 9.0, y, 9.0, 9.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod split_tests {
    use super::*;
    use crate::inventory::Inventory;
    use modapi::client::ClientContent;
    use sim::player::GameMode;
    use std::io::Write;

    /// 一张 9×9 的纯色 png。
    fn png(c: [u8; 4]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, 9, 9);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&c.repeat(81)).unwrap();
        out
    }

    /// 假的原版 jar：血条、饥饿条、氧气、效果背景和图标的精灵都有，各一个颜色。放在 rmc-test- 临时目录里。
    fn gui(tag: &str) -> (Gui, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("rmc-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut names: Vec<String> = Vec::new();
        for k in ["", "poisoned_", "frozen_"] {
            for h in ["full", "half", "full_blinking", "half_blinking"] {
                names.push(format!("gui/sprites/hud/heart/{k}{h}"));
            }
        }
        for h in ["container", "container_blinking", "absorbing_full", "absorbing_half"] {
            names.push(format!("gui/sprites/hud/heart/{h}"));
        }
        for t in ["", "_hunger"] {
            for f in ["empty", "full", "half"] {
                names.push(format!("gui/sprites/hud/food_{f}{t}"));
            }
        }
        for a in ["air", "air_bursting", "air_empty", "effect_background"] {
            names.push(format!("gui/sprites/hud/{a}"));
        }
        names.push(Effect::Hunger.icon());
        let p = dir.join("client.jar");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (i, n) in names.iter().enumerate() {
            z.start_file(format!("assets/minecraft/textures/{n}.png"), opt).unwrap();
            z.write_all(&png([i as u8 * 7, 255 - i as u8 * 5, 100, 255])).unwrap();
        }
        z.finish().unwrap();
        let mut g = Gui::new(Some(assets::Jar::open(&p).unwrap()), None, "en_us");
        g.size = (320.0, 240.0);
        (g, dir)
    }

    fn verts(cv: &Canvas) -> Vec<[u32; 8]> {
        cv.verts.iter().map(|v| [v.pos[0], v.pos[1], v.uv[0], v.uv[1], v.color[0], v.color[1], v.color[2], v.color[3]].map(f32::to_bits)).collect()
    }

    /// 没有模组层时，新入口的绘制调用序列和拆之前的 draw_meters 逐个一样。
    fn same(tag: &str, set: impl Fn(&mut Player, &mut Gui)) {
        let (mut g, dir) = gui(tag);
        let mut p = Player::new(glam::DVec3::ZERO, GameMode::Survival);
        set(&mut p, &mut g);
        let inv = Inventory::default();
        let mut a = Canvas::new(2.0, g.atlas.white);
        g.draw_meters_before(&mut a, &p);
        let mut b = Canvas::new(2.0, g.atlas.white);
        g.draw_hud_layers(&mut b, &p, &inv, ClientContent::of(&modapi::Hooks::empty()), 0.0, false);
        let mut c = Canvas::new(2.0, g.atlas.white);
        g.draw_meters(&mut c, &p);
        // 有一个什么都不画的模组层：走按顺序表分段画的路径
        let hooks = modapi::build(&[&NOP_MOD], &modapi::Env::default()).unwrap();
        let mut d = Canvas::new(2.0, g.atlas.white);
        g.draw_hud_layers(&mut d, &p, &inv, ClientContent::of(&hooks), 0.0, false);
        let _ = std::fs::remove_dir_all(dir);
        assert!(!verts(&a).is_empty() || p.mode == GameMode::Creative, "{tag}：应该画了东西");
        assert_eq!(verts(&a), verts(&b), "{tag}：新入口和拆之前的不一样");
        assert_eq!(verts(&a), verts(&c), "{tag}：拆成分段的 draw_meters 和拆之前的不一样");
        assert_eq!(verts(&a), verts(&d), "{tag}：按层的顺序表分段画的和拆之前的不一样");
    }

    static NOP_MOD: modapi::ModDef = modapi::ModDef { id: "rmc_split_nop", deps: &[], init: nop_init };

    fn nop_init(r: &mut modapi::Registrar) {
        use modapi::client::ClientRegistrar;
        r.register_layer_below(modapi::client::PLAYER_HEALTH, "rmc_split_nop:a", |_, _| {});
        r.register_layer_above(modapi::client::FOOD_LEVEL, "rmc_split_nop:b", |_, _| {});
    }

    #[test]
    fn split_survival_full() {
        same("split_full", |_, _| {});
    }

    #[test]
    fn split_dying_shake() {
        same("split_dying", |p, g| {
            p.vitals.health = 3.0;
            p.vitals.saturation = 0.0;
            p.vitals.food = 4;
            g.meters.tick = 13; // 13 % (4×3+1) == 0：饥饿条也抖
        });
    }

    #[test]
    fn split_hunger_effect() {
        same("split_hunger", |p, _| {
            p.vitals.effects.push((Effect::Hunger, 300, 0));
            p.vitals.food = 9;
        });
    }

    #[test]
    fn split_creative() {
        same("split_creative", |p, _| {
            p.mode = GameMode::Creative;
            p.vitals.effects.push((Effect::Hunger, 300, 0));
        });
    }
}
