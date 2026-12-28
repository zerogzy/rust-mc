//! 滋养和舒适（NourishmentEffect、ComfortEffect）。

use modapi::{Effect, EffectCtx, EffectTarget, MobEffect, MobEffectCategory, MobEffectProps, Registrar};

/// 不掉饥饿；要拿饱和回血的时候让开。
struct Nourishment;

impl MobEffect for Nourishment {
    fn should_apply_effect_tick_this_tick(&self, _: i32, _: u8) -> bool {
        true
    }

    fn apply_effect_tick(&self, c: &mut EffectCtx, _: u8) -> bool {
        let healing = matches!(c.target(), EffectTarget::Player(p) if p.vitals.saturation > 0.0) && c.health() < c.max_health();
        if !healing {
            c.set_exhaustion(0.0);
        }
        true
    }

    fn can_always_eat(&self) -> bool {
        true
    }
}

/// 没饱和、没再生时每 4 秒回 1 血。
struct Comfort;

impl MobEffect for Comfort {
    fn should_apply_effect_tick_this_tick(&self, left: i32, _: u8) -> bool {
        left % 80 == 0
    }

    fn apply_effect_tick(&self, c: &mut EffectCtx, _: u8) -> bool {
        let busy = matches!(c.target(), EffectTarget::Player(p) if p.vitals.saturation > 0.0 || p.vitals.has(Effect::Regeneration));
        if !busy && c.health() < c.max_health() {
            c.heal(1.0);
        }
        true
    }
}

pub fn register(r: &mut Registrar) {
    r.mob_effect("nourishment", MobEffectProps::of(MobEffectCategory::Beneficial, 0xF3_B300), Nourishment);
    r.mob_effect("comfort", MobEffectProps::of(MobEffectCategory::Beneficial, 14_545_909), Comfort);
}
