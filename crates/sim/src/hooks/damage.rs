//! 伤害和死亡的事件（openspec 变更 mod-entity-ai，design.md D9），玩家和生物都发。
//!
//! | 这里 | NeoForge 26.3 |
//! |---|---|
//! | [`LivingIncomingDamage`] | `LivingIncomingDamageEvent`（`CommonHooks.onEntityIncomingDamage`） |
//! | [`LivingDamagePre`] | `LivingDamageEvent.Pre` |
//! | [`LivingDamagePost`] | `LivingDamageEvent.Post` |
//! | [`LivingDeath`] | `LivingDeathEvent` |
//! | [`LivingExperienceDrop`] | `LivingExperienceDropEvent` |
//!
//! 生物那一侧在 `Mobs::hurt_from`、`Mobs::wound` 里触发；玩家在 `Player::hurt_in` 里触发，要用的东西先放在
//! [`DamageBus`] 里（`Player::hurt_in` 手里没有事件总线和物品栏）。

use super::{Actor, Attachments, Cancel, Cmd, Ctx, Event, Hooks, Sources, World};
use crate::item::Slot;
use crate::level::View;
use crate::mob::Mob;
use crate::player::Player;
use crate::vitals::Cause;
use std::sync::Arc;

/// 受伤或死亡的是谁。
#[derive(Clone, Copy)]
pub enum Living<'a> {
    Player(&'a Actor<'a>),
    Mob(&'a Mob),
}

impl<'a> Living<'a> {
    /// 是玩家时给出玩家。
    pub fn player(&self) -> Option<&'a Actor<'a>> {
        match *self {
            Living::Player(a) => Some(a),
            Living::Mob(_) => None,
        }
    }

    /// 是生物时给出生物。
    pub fn mob(&self) -> Option<&'a Mob> {
        match *self {
            Living::Mob(m) => Some(m),
            Living::Player(_) => None,
        }
    }
}

/// 要受伤了，护甲和减伤都还没算（NeoForge `LivingIncomingDamageEvent`）。能取消：不掉血、不击退、不进无敌时间。
///
/// 玩家的这个事件里读不到方块实体（`Ctx::block_entity` 是 None）；生物的只读得到这只生物的附件。
pub struct LivingIncomingDamage<'a> {
    pub entity: Living<'a>,
    pub source: Cause,
    /// 一开始的伤害。
    pub original_amount: f32,
    /// 一开始等于 `original_amount`；游戏用改过的值往下算（负数当 0，不是有限数的当最大值）。
    pub amount: f32,
    /// 这次受伤以后的无敌时间（刻），一开始是 20。
    pub invulnerability_ticks: i32,
    pub cancel: bool,
}

/// 护甲和减伤算完、扣血之前（NeoForge `LivingDamageEvent.Pre`）。不能取消，把 `new_damage` 改成 0 就不掉血。
pub struct LivingDamagePre<'a> {
    pub entity: Living<'a>,
    pub source: Cause,
    /// 护甲和减伤之前的伤害。
    pub original_damage: f32,
    /// 要扣的，能改。
    pub new_damage: f32,
}

/// 真的受了伤、血扣完以后（NeoForge `LivingDamageEvent.Post`）。不能取消。
///
/// 玩家的最迟在受伤后的下一刻结束之前触发，一刻里受了几次伤就按先后触发几次；生物的当场触发（死了的在死亡事件之后）。
pub struct LivingDamagePost<'a> {
    pub entity: Living<'a>,
    pub source: Cause,
    /// 护甲和减伤之前的伤害。
    pub original_damage: f32,
    /// 实际扣掉的血量。
    pub new_damage: f32,
}

/// 死因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathSource {
    /// 玩家：最后一次伤害的原因（没有记录时是魔法）。
    Damage(Cause),
    /// 生物：是不是玩家杀的。
    Mob { by_player: bool },
}

/// 玩家或生物死的时候（NeoForge `LivingDeathEvent`）：生物的在它的掉落事件之前；玩家的排在致死那一下的受伤事件之后、
/// 重生事件之前。
///
/// 能取消：不算死，血量变成 `set_health`（对应原版处理器里的 `entity.setHealth(x)`：处理器改不了实体，写在这里）。取消了又没给
/// `set_health` 的，生物不掉东西、照样倒下消失，玩家照样死。
pub struct LivingDeath<'a> {
    pub entity: Living<'a>,
    pub source: DeathSource,
    pub cancel: bool,
    pub set_health: Option<f32>,
}

/// 死了要给经验时（NeoForge `LivingExperienceDropEvent`），附魔已经算过。能取消：不给。本来就不该给的不触发；给 0 点的也触发。
pub struct LivingExperienceDrop<'a> {
    pub entity: Living<'a>,
    /// 打死它的、最近打过它的玩家。死的是玩家时引擎没有记，总是 None。
    pub attacking_player: Option<u32>,
    pub original: i32,
    /// 要给几点，能改；不大于 0 就不给。
    pub amount: i32,
    pub cancel: bool,
}

impl Cancel for LivingExperienceDrop<'_> {
    fn cancelled(&self) -> bool {
        self.cancel
    }
}
impl Cancel for LivingIncomingDamage<'_> {
    fn cancelled(&self) -> bool {
        self.cancel
    }
}
impl Cancel for LivingDamagePre<'_> {}
impl Cancel for LivingDamagePost<'_> {}
impl Cancel for LivingDeath<'_> {
    fn cancelled(&self) -> bool {
        self.cancel
    }
}

/// 处理器、数据包的附魔改过的伤害（`LivingEntity.hurtServer`）：负数当 0，NaN 和无穷当最大的有限数。
pub(crate) fn sane(amount: f32) -> f32 {
    // 先挡负数（负无穷也是 0），再看是不是有限数
    if amount < 0.0 {
        0.0
    } else if amount.is_finite() {
        amount
    } else {
        f32::MAX
    }
}

/// 玩家受伤时触发事件要用的东西，每刻开头由持有玩家的一方同步一次（`Player::sync_bus`）；没有处理器订阅这几个事件时没有。
#[derive(Clone)]
pub struct DamageBus {
    hooks: Arc<Hooks>,
    held: Slot,
    offhand: Slot,
    armor: [Slot; 4],
    /// 服务器的、世界的附件（拷贝）。
    server: Attachments,
    level: Attachments,
    world: World,
    census: Vec<u32>,
    rng: u64,
    /// 处理器交出的命令，持有玩家的一方取走执行。
    pub cmds: Vec<Cmd>,
}

impl DamageBus {
    /// 要当场触发的几个事件有没有人订阅。
    fn wanted(h: &Hooks) -> bool {
        h.has::<LivingIncomingDamage>() || h.has::<LivingDamagePre>() || h.has::<LivingDeath>()
    }

    pub(crate) fn has<E: Event>(&self) -> bool {
        self.hooks.has::<E>()
    }

    /// 触发一个玩家的事件：`make` 用事件里的玩家建事件。返回处理器改过的事件里 `take` 取出来的东西。
    pub(crate) fn fire<E: Event, R>(&mut self, p: &Player, view: &dyn View, make: impl for<'a> FnOnce(&'a Actor<'a>) -> E::Of<'a>, take: impl for<'a> FnOnce(&E::Of<'a>) -> R) -> R {
        let who = Actor { player: p, held: self.held.clone(), offhand: self.offhand.clone(), armor: self.armor.clone() };
        let data = Sources { server: Some(&self.server), level: Some(&self.level), player: Some(&p.attachments), ..Default::default() };
        let mut ctx = Ctx::new(view, self.world, &self.census, self.rng, 1).with_data(data);
        let mut ev = make(&who);
        self.hooks.fire::<E>(&mut ev, &mut ctx);
        let r = take(&ev);
        let (rng, cmds) = ctx.finish();
        self.rng = rng;
        self.cmds.extend(cmds);
        r
    }
}

impl Player {
    /// 每刻开头调：把受伤事件要用的东西同步过来（design.md D9）。没人订阅时清掉。没取走的命令留着。
    pub fn sync_bus(&mut self, lv: &crate::level::Level, held: Slot, offhand: Slot, armor: [Slot; 4]) {
        if !DamageBus::wanted(&lv.hooks) {
            self.bus = None;
            return;
        }
        let old = self.bus.take();
        let (rng, cmds) = old.map_or_else(|| (super::rng_seed(lv.seed, 0x3C6E_F372_FE94_F82B), Vec::new()), |b| (b.rng, b.cmds));
        self.bus = Some(Box::new(DamageBus {
            hooks: lv.hooks.clone(),
            held,
            offhand,
            armor,
            server: lv.shared.attachments.clone(),
            level: lv.attachments.clone(),
            world: lv.world_info(),
            census: lv.census.clone(),
            rng,
            cmds,
        }));
    }

    /// 有 `E` 的处理器时，把总线拿出来给 `f` 用（触发时要只读借整个玩家），用完放回去。
    fn with_bus<E: Event, R>(&mut self, f: impl FnOnce(&mut Self, &mut DamageBus) -> R) -> Option<R> {
        if !self.bus.as_ref().is_some_and(|b| b.has::<E>()) {
            return None;
        }
        let mut bus = self.bus.take()?;
        let r = f(self, &mut bus);
        self.bus = Some(bus);
        Some(r)
    }

    /// 受伤前事件：(改过的伤害, 无敌刻数)；None = 取消了。
    pub(crate) fn incoming(&mut self, view: &dyn View, source: Cause, damage: f32) -> Option<(f32, i32)> {
        let fired = self.with_bus::<LivingIncomingDamage, _>(|p, bus| {
            bus.fire::<LivingIncomingDamage, _>(
                p,
                view,
                |a| LivingIncomingDamage { entity: Living::Player(a), source, original_amount: damage, amount: damage, invulnerability_ticks: 20, cancel: false },
                |ev| (!ev.cancel).then(|| (sane(ev.amount), ev.invulnerability_ticks.max(0))),
            )
        });
        fired.unwrap_or(Some((damage, 20)))
    }

    /// 扣血前事件：最后要扣的。
    pub(crate) fn damage_pre(&mut self, view: &dyn View, source: Cause, original_damage: f32, damage: f32) -> f32 {
        let fired = self.with_bus::<LivingDamagePre, _>(|p, bus| {
            bus.fire::<LivingDamagePre, _>(p, view, |a| LivingDamagePre { entity: Living::Player(a), source, original_damage, new_damage: damage }, |ev| sane(ev.new_damage))
        });
        fired.unwrap_or(damage)
    }

    /// 血扣光了：当场触发死亡事件（先把攒着的受伤后事件发掉）。返回真：处理器取消了、给了血量，活下来了。
    pub(crate) fn spared(&mut self, view: &dyn View, source: Cause) -> bool {
        let health = self.with_bus::<LivingDeath, _>(|p, bus| {
            // 处理器看到的玩家已经不算活着（和生物、和事后分发时一样）
            p.vitals.dead = Some(String::new());
            for (source, new_damage, original_damage) in std::mem::take(&mut p.hurts) {
                if bus.has::<LivingDamagePost>() {
                    bus.fire::<LivingDamagePost, _>(p, view, |a| LivingDamagePost { entity: Living::Player(a), source, original_damage, new_damage }, |_| ());
                }
            }
            let health = bus.fire::<LivingDeath, _>(
                p,
                view,
                |a| LivingDeath { entity: Living::Player(a), source: DeathSource::Damage(source), cancel: false, set_health: None },
                |ev| ev.set_health.filter(|h| ev.cancel && *h > 0.0),
            );
            p.vitals.dead = None;
            health
        });
        match health {
            Some(Some(h)) => {
                self.vitals.health = h.min(self.vitals.max_health());
                true
            }
            fired => {
                self.death_told = fired.is_some();
                false
            }
        }
    }

    /// 取走受伤、死亡事件的处理器交出的命令。
    pub fn take_bus_cmds(&mut self) -> Vec<Cmd> {
        self.bus.as_mut().map_or(Vec::new(), |b| std::mem::take(&mut b.cmds))
    }
}
