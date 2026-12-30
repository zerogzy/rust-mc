//! 沾血的几种效果：往下滴血、臭得吃不下、脏手吃了会病；穿的戴的能挡，肥皂能洗。

use modapi::{Actor, Cmd, Ctx, DVec3, EffectCtx, Identifier, MobEffect, MobEffectCategory, MobEffectProps, PlayerTick, Prio, Registrar, Slot, Stack, UseItem, UseItemFinish, food};
use modapi::Effect;

use crate::table::{is_own, own};

#[derive(Clone, Copy, Debug)]
pub struct Fx {
    /// 血污：身上往下滴血。
    pub splatter: Effect,
    /// 恶臭：吃不下东西，硬吃就反胃。
    pub reek: Effect,
    /// 血迹：脚下一路滴血。
    pub trail: Effect,
    /// 手污：吃完东西随机中毒、缓慢、饥饿。
    pub hands: Effect,
}

impl Fx {
    /// 肥皂洗得掉的（SoapableMobEffect）。
    pub fn soapable(&self) -> [Effect; 4] {
        [self.splatter, self.reek, self.trail, self.hands]
    }

    /// 带在身上就能去掉哪一种。
    fn gear(&self) -> [(&'static str, Effect); 4] {
        [("mask", self.reek), ("gloves", self.hands), ("boots", self.trail), ("apron", self.splatter)]
    }
}

/// 滴血的：几分之一的机会、离脚多高、散开多大、几滴。
struct Drip {
    chance: f32,
    y: f64,
    spread: DVec3,
    count: u32,
}

impl MobEffect for Drip {
    fn should_apply_effect_tick_this_tick(&self, _: i32, _: u8) -> bool {
        self.chance > 0.0
    }

    fn apply_effect_tick(&self, c: &mut EffectCtx, _: u8) -> bool {
        if self.chance >= 1.0 || c.random_float() < self.chance {
            let lava = Identifier::parse("minecraft:falling_lava").expect("写死的粒子名");
            c.cmd(Cmd::send_particles(lava, c.pos() + DVec3::Y * self.y, self.count, self.spread, 0.0));
        }
        true
    }
}

/// 药水、奶也算，肥皂不算。
fn edible(s: &Stack) -> bool {
    own(s) != Some("soap") && (food(s.name()).is_some() || s.name().ends_with("potion"))
}

/// 身上每一格：主栏、副手 37 格，再加盔甲 4 格。
const CELLS: usize = 41;

/// 身上带着尸体（CarcassItem.inventoryTick）：每件每刻千分之一沾血，穿着屠夫靴、围裙就磨它们。
/// 每刻最多掷中一格，免得天天翻一遍物品栏。
fn stain(fx: Fx, ctx: &mut Ctx) {
    let at = (ctx.random() * 1000.0) as usize;
    if at >= CELLS {
        return;
    }
    ctx.cmd(Cmd::edit(move |cx| {
        let slot = |k: usize| -> Slot { if k < 37 { cx.items.slots[k].clone() } else { cx.items.armor[k - 37].clone() } };
        if !slot(at).is_some_and(|s| own(&s).is_some_and(|n| n.ends_with("_carcass"))) {
            return;
        }
        let creative = cx.player.mode == modapi::GameMode::Creative;
        for (k, gear, e) in [(0, "boots", fx.trail), (1, "apron", fx.splatter)] {
            match cx.items.armor[k].clone() {
                Some(s) if is_own(Some(s.clone()), gear) => {
                    if !creative {
                        cx.items.armor[k] = cx.edits.lv.wear(s, 1);
                    }
                }
                _ => cx.cmds.push(Cmd::Potion(e, 3600, 0)),
            }
        }
    }));
}

/// 身上带着口罩、手套、靴子、围裙：去掉对应的效果。有这种效果时才翻物品栏。
fn shield(fx: Fx, who: &Actor, ctx: &mut Ctx) {
    if !fx.gear().iter().any(|g| who.player.vitals.has(g.1)) {
        return;
    }
    ctx.cmd(Cmd::edit(move |cx| {
        for (gear, e) in fx.gear() {
            if cx.items.slots.iter().chain(&cx.items.armor).any(|s| is_own(s.clone(), gear)) {
                cx.cmds.push(Cmd::RemoveEffect(e));
            }
        }
    }));
}

pub fn register(r: &mut Registrar) -> Fx {
    // 五种都是一个颜色
    let bad = || MobEffectProps::of(MobEffectCategory::Harmful, 7_995_392);
    let still = || Drip { chance: 0.0, y: 0.0, spread: DVec3::ZERO, count: 0 };
    let fx = Fx {
        splatter: r.mob_effect("blood_splatter", bad(), Drip { chance: 0.2, y: 1.0, spread: DVec3::new(0.5, 0.5, 0.25), count: 1 }),
        reek: r.mob_effect("pungent_reek", bad(), still()),
        trail: r.mob_effect("blood_trail", bad(), Drip { chance: 1.0, y: -0.25, spread: DVec3::new(0.25, 0.5, 0.25), count: 3 }),
        hands: r.mob_effect("dirty_hands", bad(), still()),
    };
    // 只有动物会得：怪物戴着它的头套时
    r.mob_effect("blood_lust", bad(), still());

    r.on::<PlayerTick>(Prio::Normal, move |ev, ctx| {
        stain(fx, ctx);
        shield(fx, ev.actor, ctx);
    });
    // cancelEat：一身臭味吃不下东西、喝不下药水和奶，反胃 5 秒
    r.on::<UseItem>(Prio::Normal, move |ev, ctx| {
        let p = ev.actor.player;
        if !ev.cancel && p.vitals.has(fx.reek) && edible(&ev.item) && food(ev.item.name()).is_none_or(|f| p.can_eat(f.always)) {
            ev.cancel = true;
            ctx.cmd(Cmd::Potion(Effect::Nausea, 100, 0));
        }
    });
    // dirtyHands：脏手吃完东西，三选一往下落（中毒 + 缓慢 + 饥饿、缓慢 + 饥饿、饥饿），各 30 秒
    r.on::<UseItemFinish>(Prio::Normal, move |ev, ctx| {
        if ev.actor.player.vitals.has(fx.hands) && edible(&ev.item) {
            let k = (ctx.random() * 3.0) as usize;
            for e in [Effect::Poison, Effect::Slowness, Effect::Hunger].into_iter().skip(k) {
                ctx.cmd(Cmd::Potion(e, 600, 0));
            }
        }
    });
    fx
}
