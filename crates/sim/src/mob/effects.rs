//! 生物身上的状态效果，和生成生物、给生物加去效果的命令（openspec 变更 mod-effects-particles，design.md D5、D7、D11）。

use super::{Env, Kind, Mob, Mobs, flag, types, world_of};
use crate::damage_type::{By, indirect_magic};
use crate::thrown::{Touch, Touched};
use crate::effect::{EffectCtx, EffectTarget, MobEffect, MobEffectInstance, Op, get, particle_of, puff, puff_odds};
use crate::hooks::{Cmd, Holder, MobSpawn, Why};
use crate::level::{Event, Level, View};
use crate::vitals::{Cause, Effect};
use glam::{DVec3, IVec3};
use world::Identifier;

/// 实体 id → 种类；引擎没有的是 None。
pub fn kind_of(id: Identifier) -> Option<Kind> {
    if let Some(t) = super::types::all().iter().find(|t| t.id == id) {
        return Some(t.kind);
    }
    if id.namespace() != "minecraft" {
        return None;
    }
    Kind::named(id.path()).filter(|k| k.is_builtin())
}

impl Mob {
    /// 效果的等级（从 0 数）；没有是 None。
    pub fn effect_amp(&self, e: Effect) -> Option<u8> {
        self.effects.iter().find(|x| x.effect == e).map(|x| x.amplifier)
    }

    /// 速度、缓慢对移动速度的倍数（`MobEffects`：每级 +20%、−15%，都乘在总值上）；没有效果是 1。
    pub(super) fn effect_speed(&self) -> f32 {
        if self.effects.is_empty() {
            return 1.0;
        }
        let k = |e, per: f32| self.effect_amp(e).map_or(1.0, |a| (1.0 + per * (a as f32 + 1.0)).max(0.0));
        k(Effect::Speed, 0.2) * k(Effect::Slowness, -0.15)
    }

    /// 抗性提升以后剩下的伤害（`getDamageAfterMagicAbsorb`：每级减 20%）。
    pub(super) fn resist(&self, damage: f32) -> f32 {
        self.effect_amp(Effect::Resistance).map_or(damage, |a| damage * (1.0 - 0.2 * (a as f32 + 1.0)).max(0.0))
    }

    /// 在发光（发光效果，或者森罗的“洞察”照的）。
    pub fn glowing(&self) -> bool {
        self.glow > 0 || self.effect_amp(Effect::Glowing).is_some()
    }

    pub fn invisible(&self) -> bool {
        self.effect_amp(Effect::Invisibility).is_some()
    }
}

impl Mobs {
    /// 执行 [`Mobs::run_level_cmds`] 留下的命令：生成生物、给生物加去效果。紧跟在它后面调，在生物更新之前。
    pub fn run_effect_cmds(&mut self, v: &dyn View, env: &Env, lv: &mut Level) {
        for (from, vel, stack) in std::mem::take(&mut lv.dispensed_arrows) {
            self.dispense_arrow(from, vel, stack);
        }
        for t in std::mem::take(&mut lv.touched) {
            self.touch(v, t);
        }
        if lv.mob_cmds.is_empty() {
            return;
        }
        for c in std::mem::take(&mut lv.mob_cmds) {
            match c {
                Cmd::SpawnMob { entity, pos } => self.summon(v, env, entity, pos),
                Cmd::AddMobEffect { mob, effect } => {
                    self.give_effect(v, mob, effect);
                }
                Cmd::RemoveMobEffect { mob, effect } => {
                    if let Some(i) = self.find(mob) {
                        self.list[i].effects.retain(|x| x.effect != effect);
                    }
                }
                // mod-entity-ai design.md D7、D8
                Cmd::AddAttributeModifier { mob, attribute, modifier, permanent } => {
                    if let Some(i) = self.find(mob).filter(|&i| self.list[i].alive()) {
                        self.list[i].add_modifier(attribute, modifier, permanent);
                    }
                }
                Cmd::RemoveAttributeModifier { mob, attribute, id } => {
                    if let Some(i) = self.find(mob) {
                        self.list[i].remove_modifier(attribute, id);
                    }
                }
                Cmd::SetData { holder: Holder::Entity(mob), key, value } => match self.find(mob) {
                    Some(i) => self.list[i].set_any_data(key, &*value.0),
                    None => world::log::warn(format!("SetData：编号 {mob} 的生物不在，丢掉这条命令（附件类型 {}）", key.id())),
                },
                _ => {}
            }
        }
    }

    /// 药水、药水云对一只生物做的事（[`Touched`]）；没有这只、已经死了的不管。
    fn touch(&mut self, v: &dyn View, t: Touched) {
        let Some(i) = self.find(t.who).filter(|&i| self.list[i].alive()) else { return };
        let by = if super::is_player(t.by) { By::Player } else { self.get(t.by).map_or(By::Nobody, |o| By::Mob(o.kind)) };
        let cause = indirect_magic(by);
        match t.what {
            Touch::Effect(e) => self.give_effect(v, t.who, e),
            Touch::Instant { effect: Effect::Mod(n), amplifier, scale } if crate::effect::is_instantaneous(Effect::Mod(n)) => {
                let Some(ty) = get(n) else { return };
                let seed = self.u64();
                let mut c = EffectCtx::new(EffectTarget::Mob(&self.list[i]), seed);
                ty.behaviour.apply_instantaneous_effect(&mut c, amplifier, scale);
                let (ops, cmds) = (std::mem::take(&mut c.ops), std::mem::take(&mut c.cmds));
                for op in ops {
                    match op {
                        // 躲药水的（末影人）只有水伤得到
                        Op::Hurt(_) if t.bottle && types::get(self.list[i].kind).is_some_and(|t| t.builder.class.potion_hurt.is_some()) => {
                            if !self.invulnerable(i, cause) {
                                self.class_potion_hurt(v, i);
                            }
                        }
                        Op::Hurt(d) => _ = self.hurt_from(v, i, d, cause, t.by, Some(t.from), 0.4),
                        Op::Heal(d) => heal(&mut self.list[i], d),
                        Op::Exhaustion(_) => {}
                    }
                }
                self.out.events.extend(cmds.into_iter().map(Event::Cmd));
            }
            Touch::Instant { .. } => {}
            Touch::Water => {
                if types::get(self.list[i].kind).is_some_and(|t| t.builder.class.sensitive_to_water) {
                    if types::get(self.list[i].kind).is_some_and(|t| t.builder.class.potion_hurt.is_some()) {
                        // `EnderMan.hurtServer` 里药水是单独一支，不走后一半的传送；死了照样掉抱着的方块
                        if !self.invulnerable(i, cause) {
                            self.hurt_taken(v, i, 1.0, cause, t.by, Some(t.from), 0.4);
                            if !self.list[i].alive() {
                                self.class_after_hurt_at(v, i, cause, t.by);
                            }
                            self.class_potion_hurt(v, i);
                        }
                    } else {
                        self.hurt_from(v, i, 1.0, cause, t.by, Some(t.from), 0.4);
                    }
                }
                if self.list[i].alive() && self.list[i].fire > 0 {
                    self.list[i].fire = 0;
                    let pitch = 1.6 + (self.f() - self.f()) * 0.4;
                    self.out.cry(self.list[i].pos, "entity.generic.extinguish_fire", 0.7, pitch);
                }
            }
        }
    }

    /// 给一只加效果；没有这只、已经死了的不管。
    pub(crate) fn give_effect(&mut self, v: &dyn View, mob: u32, effect: MobEffectInstance) {
        if let Some(i) = self.find(mob).filter(|&i| self.list[i].alive()) {
            self.put_effect(v, i, effect);
        }
    }

    /// 给第 `i` 只加效果，死了的也加（`LivingEntity.addEffect` 不看死活）。
    pub(super) fn put_effect(&mut self, v: &dyn View, i: usize, effect: MobEffectInstance) {
        let mut m = self.take_shell(i);
        self.add_effect(v, &mut m, effect);
        self.list[i] = m;
    }

    /// 把第 `i` 只拿出来单独算，原处留一个“死的”空壳（同 `Mobs::tick`）。
    pub(super) fn take_shell(&mut self, i: usize) -> Mob {
        let m = &mut self.list[i];
        let shell = Mob { id: m.id, death: 1, pos: m.pos, ..Mob::default() };
        std::mem::replace(m, shell)
    }

    /// `EntityType.spawn(level, pos, MOB_SUMMONED)`：先触发生物生成事件，取消了就不出现。
    fn summon(&mut self, v: &dyn View, env: &Env, entity: Identifier, at: IVec3) {
        let Some(kind) = kind_of(entity) else {
            return world::log::warn_once(format!("生成生物：没有 {entity} 这种生物，不生成"));
        };
        self.hs.world = world_of(env, self.dimension);
        let pos = at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let mut ev = MobSpawn { kind, pos, baby: false, why: Why::Summoned, health: kind.spec().hp, keep: !super::goes_away(kind), near: None, cancel: false };
        self.fire::<MobSpawn>(v, &mut ev, true);
        if ev.cancel {
            return;
        }
        let id = self.spawn(kind, pos, false, false);
        self.finalize_spawn(id, Why::Summoned, &mut None);
        let hooked = self.hs.hooks.has::<MobSpawn>();
        if let Some(i) = self.find(id) {
            let m = &mut self.list[i];
            m.set(flag::KEEP, ev.keep);
            if hooked && ev.health != kind.spec().hp {
                m.health = ev.health;
            }
            // Mob.playAmbientSound
            let m = self.list[i].clone();
            self.say(&m);
        }
    }

    pub(super) fn add_effect(&mut self, v: &dyn View, m: &mut Mob, new: MobEffectInstance) {
        if let Effect::Mod(n) = new.effect
            && get(n).is_none()
        {
            return;
        }
        if !types::can_be_affected(m.kind, new.effect) {
            return;
        }
        let fresh = match m.effects.iter_mut().find(|x| x.effect == new.effect) {
            Some(x) => {
                x.update(&new);
                false
            }
            None => {
                m.effects.push(new);
                true
            }
        };
        if let Effect::Mod(n) = new.effect {
            self.effect_call(v, m, n, |b, c| {
                if fresh {
                    b.on_effect_added(c, new.amplifier);
                }
                b.on_effect_started(c, new.amplifier);
            });
        }
    }

    /// 调一次模组效果的回调，做掉它记下的扣血、加血；命令放进 `out.events`。
    fn effect_call<R: Default>(&mut self, v: &dyn View, m: &mut Mob, n: u16, f: impl FnOnce(&dyn MobEffect, &mut EffectCtx) -> R) -> R {
        let Some(t) = get(n) else { return R::default() };
        let seed = self.u64();
        let mut c = EffectCtx::new(EffectTarget::Mob(m), seed);
        let r = f(&*t.behaviour, &mut c);
        let (ops, cmds) = (std::mem::take(&mut c.ops), std::mem::take(&mut c.cmds));
        for op in ops {
            match op {
                Op::Hurt(d) => self.wound(v, m, Cause::Magic, d),
                Op::Heal(d) => heal(m, d),
                // 生物没有饥饿
                Op::Exhaustion(_) => {}
            }
        }
        self.out.events.extend(cmds.into_iter().map(Event::Cmd));
        r
    }

    /// 效果走一刻（`LivingEntity.tickEffects`）。`m` 是拿出来单独算的那只，活着才调。
    pub(super) fn tick_effects(&mut self, v: &dyn View, m: &mut Mob) {
        let mut i = 0;
        while i < m.effects.len() {
            let MobEffectInstance { effect, duration, amplifier, .. } = m.effects[i];
            // -1 是不会完的（`MobEffectInstance.INFINITE_DURATION`），按实体走了几刻算
            let endless = duration == -1;
            let clock = if endless { self.tick_count() as i32 } else { duration };
            // RegenerationMobEffect、PoisonMobEffect：n >> 等级，Java 的移位只看低 5 位
            let every = |n: i32| {
                let n = n.wrapping_shr(amplifier as u32);
                n <= 0 || clock % n == 0
            };
            let keep = (duration > 0 || endless)
                && match effect {
                    Effect::Regeneration if every(50) => {
                        heal(m, 1.0);
                        true
                    }
                    Effect::Poison if every(25) && m.health > 1.0 => {
                        self.wound(v, m, Cause::Magic, 1.0);
                        true
                    }
                    Effect::Mod(n) => match get(n) {
                        Some(t) if t.behaviour.should_apply_effect_tick_this_tick(clock, amplifier) => self.effect_call(v, m, n, |b, c| b.apply_effect_tick(c, amplifier)),
                        Some(_) => true,
                        None => false,
                    },
                    _ => true,
                };
            if keep && (duration > 1 || endless) {
                m.effects[i].duration -= !endless as i32;
                i += 1;
            } else {
                m.effects.remove(i);
            }
        }
        if !m.alive() {
            return;
        }
        let list: Vec<_> = m.effects.iter().filter(|x| x.visible).filter_map(|x| particle_of(x.effect)).collect();
        if list.is_empty() {
            return;
        }
        let odds = puff_odds(m.invisible(), m.effects.iter().map(|x| (x.visible, x.ambient)));
        let b = m.bbox();
        if let Some(p) = puff(&list, odds, b.min, b.max, || self.f()) {
            self.out.events.push(Event::Particles(p));
        }
    }
}

fn heal(m: &mut Mob, n: f32) {
    if m.alive() && m.health > 0.0 {
        m.health = (m.health + n).clamp(0.0, m.max_hp());
        // 「加」负的（瞬间治疗的等级大到移位溢出）加到 0：照 tickDeath 倒下，没走 die，不掉东西
        if m.health <= 0.0 {
            m.death = 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        let k = |s: &str| kind_of(Identifier::parse(s).unwrap());
        assert_eq!(k("minecraft:chicken"), Some(Kind::Chicken));
        assert_eq!(k("farmers_dislikes:cow"), None);
        assert_eq!(k("minecraft:warden"), None);
        assert_eq!(k("othermod:cow"), None);
    }

    #[test]
    fn speed_and_resistance() {
        let mut m = Mob::default();
        assert_eq!((m.effect_speed(), m.resist(5.0)), (1.0, 5.0));
        m.effects.push(MobEffectInstance::new(Effect::Slowness, 10, 1));
        assert!((m.effect_speed() - 0.7).abs() < 1e-6);
        m.effects.push(MobEffectInstance::new(Effect::Resistance, 10, 9));
        assert_eq!(m.resist(5.0), 0.0);
    }
}
