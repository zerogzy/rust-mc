//! 十二种效果（ModEffects、`event/effect/*`、LivingEntityMixin、InstantSmeltingEffect）。
//!
//! 硫磺（幻翼躲开）、芥末（苦力怕躲开）、弹射闪避里生物那一半：游戏里还没有这些生物和箭，只有效果本身。

use modapi::building::sim::player::Player;
use modapi::building::world::blocks::flag;
use modapi::{
    BlockDrops, BlockId, Cause, Cmd, Ctx, DVec3, DeathSource, Effect, EffectCtx, EffectTarget, IVec3, Identifier, Living, LivingDamagePre, LivingDeath, LivingIncomingDamage, MobEffect, MobEffectCategory,
    MobEffectInstance, MobEffectProps, PlayerTick, Prio, Registrar, Stack, UseItemFinish, food, reg, rules,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::hand::{is, on, tag};

/// 没有自己动作的：别处看它在不在。
struct Still;
impl MobEffect for Still {}

/// 疾跑时饥饿消耗清零。
struct Vigor;

impl MobEffect for Vigor {
    fn should_apply_effect_tick_this_tick(&self, _: i32, _: u8) -> bool {
        true
    }

    fn apply_effect_tick(&self, c: &mut EffectCtx, _: u8) -> bool {
        if matches!(c.target(), EffectTarget::Player(p) if p.sprinting) {
            c.set_exhaustion(0.0);
        }
        true
    }
}

/// 踩着雪和冰：1.1 + (1 − 摩擦) × 0.5。
struct TundraStrider;

impl MobEffect for TundraStrider {
    fn block_speed_factor(&self, on: &dyn Fn() -> BlockId) -> Option<f32> {
        let id = on();
        tag(id, "kaleidoscope_cookery:tundra_strider_speed_blocks").then(|| 1.1 + (1.0 - reg().block(id).friction).max(0.0) * 0.5)
    }
}

/// 按下潜行往上蹿 0.75，冒云、放屁声。
struct Flatulence;

impl MobEffect for Flatulence {
    fn on_shift_pressed(&self, p: &mut Player) {
        p.delta.y += 0.75;
        p.puffs.push(("cloud", p.pos + DVec3::Y * 0.25, DVec3::splat(0.25), 10));
        let pitch = 0.8 + p.vitals.rand() * 0.4;
        p.sound("kaleidoscope_cookery:entity.fart", 1.0, pitch, 0.0);
    }
}

/// 周围 5×3×5 有没有点着的、或者热的方块。
fn near_heat(p: DVec3, ctx: &Ctx) -> bool {
    let p = p.floor().as_ivec3();
    let hot = |id| on(id, "lit") || tag(id, "kaleidoscope_cookery:warmth_heat_source_blocks");
    (-2..=2).any(|x| (-1..=1).any(|y| (-2..=2).any(|z| hot(ctx.block(p + IVec3::new(x, y, z))))))
}

#[derive(Clone, Copy)]
struct Fx {
    warmth: Effect,
    shield: Effect,
    preservation: Effect,
    hinder: Effect,
    dodge: Effect,
    smelting: Effect,
    vitality: Effect,
}

/// 被玩家打中的生物：编号、谁打的；打死的另记种类和地方。攻击者身上有什么效果要到他自己那一刻才查得到。
#[derive(Default)]
struct Struck {
    hit: Vec<(u32, u32)>,
    dead: Vec<(u32, modapi::Kind, DVec3)>,
}

type Log = Arc<Mutex<Struck>>;

fn lock(l: &Log) -> MutexGuard<'_, Struck> {
    l.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 每刻：烤火回血、一身农夫装备下水、打中的减速、打死的留一只幼崽。
fn tick(fx: Fx, ev: &PlayerTick, ctx: &mut Ctx, log: &Log) {
    let p = ev.actor.player;
    let v = &p.vitals;
    if let Some(e) = v.effects.iter().find(|e| e.0 == fx.warmth)
        && e.1 % 20 == 0
        && v.health < v.max_health()
        && near_heat(p.pos, ctx)
    {
        ctx.cmd(Cmd::SetHealth(v.health + 1.0));
    }
    // ArmorEffectEvent：四件都是农夫的，泡在水里有海豚的恩惠（引擎有了这种效果才给）
    if ev.tick % 20 == 0
        && p.water > 0.0
        && ev.actor.armor.iter().all(|s| is(s.clone(), "kaleidoscope_cookery:farmer_armor"))
        && let Some(grace) = Effect::parse("dolphins_grace")
    {
        ctx.cmd(Cmd::AddEffect(MobEffectInstance::new(grace, 25, 0).show_icon(false)));
    }
    let (hinder, vitality) = (v.has(fx.hinder), v.has(fx.vitality));
    let l = lock(log);
    if l.hit.is_empty() && l.dead.is_empty() {
        return;
    }
    drop(l);
    let log = log.clone();
    ctx.cmd(Cmd::edit_mobs(move |cx| {
        let mut l = lock(&log);
        for (mob, by) in std::mem::take(&mut l.hit) {
            if by != cx.id {
                l.hit.push((mob, by));
            } else if hinder {
                let effect = MobEffectInstance::new(Effect::Slowness, 100, 1);
                cx.cmds.push(Cmd::AddMobEffect { mob, effect });
            }
        }
        for (by, kind, pos) in std::mem::take(&mut l.dead) {
            if by != cx.id {
                l.dead.push((by, kind, pos));
            } else if vitality {
                cx.mobs.spawn(kind, pos, true, false);
            }
        }
    }));
}

/// 饱腹代偿：伤害全挡（最多 64），每挡 1 点扣 2 点消耗，凋零、魔法这些翻倍。
fn absorb(ev: &mut LivingDamagePre, p: &Player, fx: Fx) -> f32 {
    let v = &p.vitals;
    if ev.source.bypasses_invulnerability() || !v.has(fx.shield) || v.has(Effect::Hunger) || v.food < 4 || ev.new_damage <= 0.0 {
        return 0.0;
    }
    let taken = ev.new_damage.min(64.0);
    ev.new_damage -= taken;
    // `#kaleidoscope_cookery:satiated_shield_weakness`
    let weak = matches!(ev.source, Cause::Magic | Cause::InWall | Cause::Freeze | Cause::Explosion | Cause::Lightning | Cause::Firework)
        || ev.source.is_explosion()
        || matches!(ev.source, Cause::Typed(t) if matches!(&*t.ty.id, "minecraft:wither_skull" | "minecraft:wither" | "minecraft:sonic_boom" | "minecraft:indirect_magic" | "minecraft:in_wall" | "minecraft:freeze" | "minecraft:lightning_bolt"));
    (taken * 2.0).round() * if weak { 2.0 } else { 1.0 }
}

/// `LivingEntity.randomTeleport`：从那一点往下找到能站的地面，身子放得下、没有水才算。
fn landing(ctx: &Ctx, at: DVec3) -> Option<DVec3> {
    let solid = |p: IVec3| reg().state(ctx.block(p)).flag(flag::BLOCKS_MOTION);
    let mut p = at.floor().as_ivec3();
    while !solid(p - IVec3::Y) {
        p.y -= 1;
        if p.y <= ctx.height().min_y() {
            return None;
        }
    }
    let free = |q: IVec3| !solid(q) && !matches!(reg().block(ctx.block(q)).name, "water" | "lava");
    (free(p) && free(p + IVec3::Y)).then(|| DVec3::new(at.x, p.y as f64, at.z))
}

/// 弹射闪避：打不着，往旁边闪一下，扣 10 秒。
fn dodge(ev: &mut LivingIncomingDamage, p: &Player, ctx: &mut Ctx, fx: Fx) {
    let Some(&(_, left, amp)) = p.vitals.effects.iter().find(|e| e.0 == fx.dodge) else { return };
    // `#minecraft:is_projectile`
    const SHOT: [&str; 8] = ["arrow", "trident", "mob_projectile", "unattributed_fireball", "fireball", "wither_skull", "thrown", "wind_charge"];
    if !matches!(ev.source, Cause::Typed(t) if t.ty.id.strip_prefix("minecraft:").is_some_and(|n| SHOT.contains(&n))) {
        return;
    }
    ev.cancel = true;
    for _ in 0..16 {
        let mut r = || (ctx.random() as f64 - 0.5) * 3.0;
        let at = p.pos + DVec3::new(r(), r(), r());
        if let Some(pos) = landing(ctx, at) {
            let name = Identifier::parse("minecraft:entity.enderman.teleport").expect("写死的名字");
            ctx.cmd(Cmd::PlaySound { name, pos: p.pos, volume: 1.0, pitch: 1.0 });
            ctx.cmd(Cmd::Teleport { pos, rot: None });
            break;
        }
    }
    ctx.cmd(Cmd::RemoveEffect(fx.dodge));
    if left > 200 {
        ctx.cmd(Cmd::Potion(fx.dodge, left - 200, amp));
    }
}

/// `c:ores`：NeoForge 的标签，引擎不带，原版的按名字认。
fn ore(id: BlockId) -> bool {
    let name = reg().block(id).name;
    name.ends_with("_ore") || name == "ancient_debris" || tag(id, "c:ores")
}

/// 即时熔炼：挖矿石，掉落里前 `n` 个能烧的换成烧好的，换出来的排前面，剩下的照掉。
fn smelted(mut list: Vec<Stack>, n: u8) -> Vec<Stack> {
    let (mut left, mut out) = (n, Vec::new());
    for s in &mut list {
        if left == 0 {
            break;
        }
        if let Some((r, _)) = rules().cook_in("furnace", s.id) {
            let k = left.min(s.count);
            s.count -= k;
            left -= k;
            out.extend(r.with(r.count.saturating_mul(k)));
        }
    }
    if !out.is_empty() {
        out.extend(list.drain(..).filter(|s| s.count > 0));
        return out;
    }
    list
}

pub fn register(r: &mut Registrar) {
    let good = |color: u32| MobEffectProps::of(MobEffectCategory::Beneficial, color);
    r.mob_effect("flatulence", good(16_762_566), Flatulence);
    r.mob_effect("tundra_strider", good(10_615_036), TundraStrider);
    let warmth = r.mob_effect("warmth", good(16_736_014), Still);
    let shield = r.mob_effect("satiated_shield", good(16_716_563), Still);
    r.mob_effect("vigor", good(8_700_706), Vigor);
    r.mob_effect("sulfur", good(15_251_294), Still);
    r.mob_effect("mustard", good(5_926_153), Still);
    let preservation = r.mob_effect("preservation", good(11_454_009), Still);
    let hinder = r.mob_effect("hinder", good(10_387_034), Still);
    let dodging = r.mob_effect("projectile_dodge", good(9_316_343), Still);
    let smelting = r.mob_effect("instant_smelting", good(15_760_412), Still);
    let vitality = r.mob_effect("vitality", good(6_987_342), Still);
    let fx = Fx { warmth, shield, preservation, hinder, dodge: dodging, smelting, vitality };

    let log = Log::default();
    let hits = log.clone();
    r.on::<LivingDamagePre>(Prio::Normal, move |ev, ctx| match ev.entity {
        Living::Player(a) => {
            let cost = absorb(ev, a.player, fx);
            if cost > 0.0 {
                ctx.cmd(Cmd::Exhaust(cost));
            }
        }
        Living::Mob(m) if matches!(ev.source, Cause::PlayerAttack) => {
            let mut l = lock(&hits);
            if l.hit.len() > 256 {
                l.hit.clear();
            }
            l.hit.push((m.id, m.attacker));
        }
        Living::Mob(_) => {}
    });
    let deaths = log.clone();
    r.on::<LivingDeath>(Prio::Last, move |ev, _| {
        // 能喂的就是 AgeableMob；僵尸那一支游戏里还没有
        if let (Living::Mob(m), DeathSource::Mob { by_player: true }, false) = (&ev.entity, ev.source, ev.cancel)
            && !m.baby()
            && !m.kind.spec().food.is_empty()
        {
            let mut l = lock(&deaths);
            if l.dead.len() > 256 {
                l.dead.clear();
            }
            l.dead.push((m.attacker, m.kind, m.pos));
        }
    });
    r.on::<LivingIncomingDamage>(Prio::Normal, move |ev, ctx| {
        if let Living::Player(a) = ev.entity {
            dodge(ev, a.player, ctx, fx);
        }
    });
    // PreservationEvent：吃完去掉这样食物带的坏效果
    r.on::<UseItemFinish>(Prio::Normal, move |ev, ctx| {
        if ev.actor.player.vitals.has(fx.preservation)
            && let Some(f) = food(ev.item.name())
        {
            f.effects.iter().filter(|e| !e.0.good()).for_each(|e| ctx.cmd(Cmd::RemoveEffect(e.0)));
        }
    });
    r.on::<BlockDrops>(Prio::First, move |ev, _| {
        if let Some(amp) = ev.actor.and_then(|a| a.player.vitals.amp(fx.smelting))
            && ore(ev.state)
        {
            ev.drops = smelted(std::mem::take(&mut ev.drops), amp.saturating_add(1));
        }
    });
    r.on::<PlayerTick>(Prio::Normal, move |ev, ctx| tick(fx, ev, ctx, &log));
}

