//! 生物受伤、死亡时的事件（openspec 变更 mod-entity-ai，design.md D9）。没人订阅时每处只剩一次判断。

use super::{Mob, Mobs, is_player};
use crate::hooks::damage::sane;
use crate::hooks::{DeathSource, Living, LivingDamagePost, LivingDamagePre, LivingDeath, LivingIncomingDamage};
use crate::level::View;
use crate::vitals::Cause;

/// 死亡事件的结果。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Fate {
    /// 照常死、掉东西。
    Die,
    /// 取消了、没给血量：不掉东西，照样倒下消失。
    Quiet,
    /// 取消了，留这么多血。
    Live(f32),
}

impl Mobs {
    /// 把第 `i` 只拿出来给 `f` 看，看完放回去（触发事件要借整个 `Mobs`）。
    pub(super) fn aside<R>(&mut self, i: usize, f: impl FnOnce(&mut Self, &Mob) -> R) -> R {
        let m = self.take_shell(i);
        let r = f(self, &m);
        self.list[i] = m;
        r
    }

    /// 受伤前事件：(改过的伤害, 无敌刻数)；None = 取消了。
    pub(super) fn incoming(&mut self, v: &dyn View, m: &Mob, source: Cause, damage: f32) -> Option<(f32, u8)> {
        let mut ev = LivingIncomingDamage { entity: Living::Mob(m), source, original_amount: damage, amount: damage, invulnerability_ticks: 20, cancel: false };
        self.fire::<LivingIncomingDamage>(v, &mut ev, false);
        (!ev.cancel).then(|| (sane(ev.amount), ev.invulnerability_ticks.clamp(0, 255) as u8))
    }

    /// 扣血前事件：最后要扣的。
    pub(super) fn damage_pre(&mut self, v: &dyn View, m: &Mob, source: Cause, original_damage: f32, damage: f32) -> f32 {
        let mut ev = LivingDamagePre { entity: Living::Mob(m), source, original_damage, new_damage: damage };
        self.fire::<LivingDamagePre>(v, &mut ev, false);
        sane(ev.new_damage)
    }

    /// 受伤后事件。
    pub(super) fn damage_post(&mut self, v: &dyn View, m: &Mob, source: Cause, original_damage: f32, new_damage: f32) {
        self.fire::<LivingDamagePost>(v, &mut LivingDamagePost { entity: Living::Mob(m), source, original_damage, new_damage }, false);
    }

    /// 死亡事件，照 `LivingEntity.die` 里 `CommonHooks.onLivingDeath`，在掉落之前。
    pub(super) fn fate(&mut self, v: &dyn View, m: &Mob, by: u32) -> Fate {
        let mut ev = LivingDeath { entity: Living::Mob(m), source: DeathSource::Mob { by_player: is_player(by) }, cancel: false, set_health: None };
        self.fire::<LivingDeath>(v, &mut ev, false);
        if !ev.cancel {
            return Fate::Die;
        }
        // 屠宰刀换的那张表只管这一刀
        self.butcher = None;
        match ev.set_health {
            Some(h) if h > 0.0 => Fate::Live(h.min(m.max_hp())),
            _ => Fate::Quiet,
        }
    }
}
