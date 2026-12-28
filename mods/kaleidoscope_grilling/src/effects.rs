//! 五种效果（GrillingMobEffect、AdvancedSeasoningHandler、InvincibleHandler）：重金属替死一次再中毒，龙血加血量上限，
//! 麻痹让准星打转（画在客户端），无敌挡掉全部伤害。

use modapi::{
    AttachKey, AttachmentType, Cause, Cmd, DVec3, Effect, EffectCtx, Holder, Identifier, Living, LivingDeath, LivingIncomingDamage, MobEffect, MobEffectCategory, MobEffectProps, ModifierOperation, PlayerAttribute, PlayerTick, Prio, Registrar,
};

struct Still;
impl MobEffect for Still {}

/// 重金属中毒：喝牛奶解不掉。
struct Poisoning;
impl MobEffect for Poisoning {
    fn curable(&self) -> bool {
        false
    }
}

/// 龙血：一级多 6 点血，二级 10 点，多出来的当场补满。
struct DragonBlood;

fn extra_health(amplifier: u8) -> f64 {
    if amplifier > 0 { 10.0 } else { 6.0 }
}

impl MobEffect for DragonBlood {
    fn modifier_amount(&self, _: f64, amplifier: u8) -> f64 {
        extra_health(amplifier)
    }

    fn on_effect_added(&self, c: &mut EffectCtx, amplifier: u8) {
        c.heal(extra_health(amplifier) as f32);
    }
}

/// 替死以后中毒多久（HEAVY_METAL_COOLDOWN_TICKS）。
const POISONED: i32 = 12000;

fn id(name: &str) -> Identifier {
    Identifier::parse(name).expect("写死的名字")
}

pub fn sound(name: &str, pos: DVec3, volume: f32, pitch: f32) -> Cmd {
    Cmd::PlaySound { name: id(name), pos, volume, pitch }
}

pub fn particles(name: &str, pos: DVec3, count: u32, spread: DVec3, speed: f64) -> Cmd {
    Cmd::send_particles(id(name), pos, count, spread, speed)
}

pub fn effect(name: &str) -> Option<Effect> {
    kaleidoscope_cookery::table::effect(name)
}

pub fn register(r: &mut Registrar) {
    let good = |c: u32| MobEffectProps::of(MobEffectCategory::Beneficial, c);
    let metal = r.mob_effect("heavy_metal", good(7_370_109), Still);
    let poisoned = r.mob_effect("heavy_metal_poisoning", MobEffectProps::of(MobEffectCategory::Harmful, 5_199_197), Poisoning);
    r.mob_effect("dragon_blood", good(8_197_944).attribute_modifier(PlayerAttribute::MaxHealth, 6.0, ModifierOperation::AddValue), DragonBlood);
    r.mob_effect("numb", MobEffectProps::of(MobEffectCategory::Neutral, 14_197_290), Still);
    let invincible = r.mob_effect("invincible", good(16_766_026), Still);
    // 上次无敌挡伤害响了是哪一刻
    let shown: AttachKey<u64> = r.attachment("invincible_feedback", AttachmentType::builder(u64::default).build());

    r.on::<LivingDeath>(Prio::Normal, move |ev, ctx| {
        let Living::Player(a) = &ev.entity else { return };
        let v = &a.player.vitals;
        if ev.cancel || !v.has(metal) || v.has(poisoned) {
            return;
        }
        ev.cancel = true;
        ev.set_health = Some(1.0);
        let at = a.player.pos;
        ctx.cmd(Cmd::RemoveEffect(metal));
        ctx.cmd(Cmd::Potion(poisoned, POISONED, 0));
        ctx.cmd(sound("minecraft:item.totem.use", at, 1.0, 1.0));
        ctx.cmd(particles("minecraft:totem_of_undying", at + DVec3::Y, 60, DVec3::new(0.4, 0.6, 0.4), 0.5));
    });
    r.on::<LivingIncomingDamage>(Prio::First, move |ev, ctx| {
        let Living::Player(a) = &ev.entity else { return };
        // 只有 /kill 那种伤害挡不住
        let kill = matches!(ev.source, Cause::Typed(t) if t.ty.id == "minecraft:generic_kill");
        if ev.cancel || kill || !a.player.vitals.has(invincible) {
            return;
        }
        ev.cancel = true;
        let now = ctx.game_time();
        if a.player.attachments.get(shown).is_some_and(|&t| now < t + 6) {
            return;
        }
        ctx.cmd(Cmd::set_data(Holder::Player, shown, now));
        let p = a.player.pos;
        let mid = p + DVec3::Y * 1.8 * 0.55;
        ctx.cmd(sound("minecraft:item.shield.block", p, 0.7, 1.25));
        ctx.cmd(particles("minecraft:electric_spark", mid, 8, DVec3::new(0.35, 0.45, 0.35), 0.08));
        ctx.cmd(particles("minecraft:end_rod", mid, 4, DVec3::new(0.25, 0.35, 0.25), 0.03));
    });
    r.on::<PlayerTick>(Prio::Normal, move |ev, ctx| {
        if ev.tick % 10 == 0 && ev.actor.player.vitals.has(invincible) {
            let a = ctx.random() as f64 * std::f64::consts::TAU;
            let y = 0.3 + ctx.random() as f64 * 1.4;
            ctx.cmd(particles("minecraft:electric_spark", ev.actor.player.pos + DVec3::new(a.cos() * 0.45, y, a.sin() * 0.45), 1, DVec3::ZERO, 0.0));
        }
    });
}
