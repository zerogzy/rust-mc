//! 十二种效果。时长、等级在每瓶酒的表里（`table::drink_levels`）。

use modapi::building::world::blocks::flag;
use modapi::dir::*;
use modapi::player::Player;
use modapi::{
    AIR, Cmd, Ctx, DVec3, DeathSource, EditCx, Effect, EffectCtx, EffectTarget, IVec3, Living, LivingDeath, MobEffect, MobEffectCategory, MobEffectProps, MobsCx, ModifierOperation,
    PlayerAttribute, PlayerTick, Prio, Registrar, mob_flag, reg,
};
use std::sync::{Arc, Mutex, PoisonError};

use crate::blocks::{K, kind};
use crate::hand::num;
use crate::table::{Entry, NS, effect};

/// 喝下去的一样效果：照概率抽。
pub fn drink(e: &Entry, roll: f32, health: f32) -> Option<Cmd> {
    if roll >= e.3 {
        return None;
    }
    match e.0.as_str() {
        // 瞬间治疗：4 << 等级
        "instant_health" => Some(Cmd::SetHealth(health + (4u32 << e.2.min(8)) as f32)),
        n => Some(Cmd::Potion(effect(n)?, if instant(n) { 1 } else { e.1 * 20 }, e.2)),
    }
}

/// 喝下去当场起作用的（InstantenousMobEffect）。
pub fn instant(name: &str) -> bool {
    matches!(name, "shriek_attack" | "upside_down" | "zenith" | "instant_health")
}

/// 没有自己动作的：只有属性，或者别处看它在不在。
struct Still;
impl MobEffect for Still {}

/// 一上身就做一次的。
struct Once(fn(&mut MobsCx));

impl MobEffect for Once {
    fn on_effect_started(&self, c: &mut EffectCtx, _: u8) {
        if matches!(c.target(), EffectTarget::Player(_)) {
            c.cmd(Cmd::edit_mobs(self.0));
        }
    }
}

fn eye(p: &Player) -> DVec3 {
    p.pos + DVec3::Y * p.eye_height_target() as f64
}

/// ShriekAttackEffect：伤害 = 自己血量 × 1.2，打看的方向 32 格内离视线 1 + 半宽以内的，往前上推一下。
fn shriek(cx: &mut MobsCx) {
    let (from, look) = (eye(cx.player), cx.player.look_vector().as_dvec3());
    let damage = cx.player.vitals.health * 1.2;
    cx.edits.lv.sound_at(cx.player.pos, "entity.warden.sonic_boom", 1.0, 1.0);
    let push = DVec3::new(look.x, 0.0, look.z);
    let push = if push.length_squared() < 0.001 { DVec3::ZERO } else { push.normalize() };
    for k in 0..cx.mobs.list.len() {
        let m = &cx.mobs.list[k];
        if !m.alive() || Some(m.id) == cx.vehicle {
            continue;
        }
        let c = m.pos + DVec3::Y * (m.height() / 2.0);
        let along = (c - from).dot(look);
        if !(0.0..=32.0).contains(&along) || (from + look * along).distance(c) > 1.0 + m.width() / 2.0 {
            continue;
        }
        if cx.mobs.hurt(&*cx.edits, k, damage, cx.id, None, 0.0) {
            cx.mobs.list[k].vel += DVec3::new(push.x * 0.63, 0.28, push.z * 0.63);
        }
    }
    for n in 1..=16 {
        cx.edits.lv.puff("sonic_boom", from + look * (2.0 * n as f64), DVec3::ZERO, 1);
    }
}

/// UpsideDownEffect：16 格内的生物都倒过来（像叫 Grumm 的）。
fn upside_down(cx: &mut MobsCx) {
    let area = cx.player.bbox().inflate(DVec3::splat(16.0));
    for m in cx.mobs.list.iter_mut().filter(|m| m.alive() && m.bbox().intersects(&area)) {
        m.flags |= mob_flag::GRUMM;
    }
}

/// ZenithEffect.performEffect：脚下这一列 MOTION_BLOCKING 高度以下就传送上去，给饥饿 30 秒。
fn zenith(cx: &mut MobsCx) {
    let pos = cx.player.pos;
    let b = pos.floor().as_ivec3();
    let e = &mut *cx.edits;
    let solid = |y: i32| {
        let id = e.get(IVec3::new(b.x, y, b.z));
        reg().state(id).flag(flag::BLOCKS_MOTION) || modapi::combat::fluid_of(id).is_some()
    };
    let Some(top) = e.world.height().ys().rev().find(|&y| solid(y)) else { return };
    if b.y > top {
        return;
    }
    let to = DVec3::new(b.x as f64 + 0.5, (top + 1) as f64, b.z as f64 + 0.5);
    for at in [pos, to] {
        e.lv.sound_at(at, "item.chorus_fruit.teleport", 1.0, 1.0);
    }
    cx.cmds.extend([Cmd::Teleport { pos: to, rot: None }, Cmd::Potion(Effect::Hunger, 600, 0)]);
}

/// VisionEffect：每 50 刻，6 × min(等级 + 1, 3) 格内的生物发光 3 秒；有新亮的响一声。
struct Vision;

impl MobEffect for Vision {
    fn should_apply_effect_tick_this_tick(&self, left: i32, _: u8) -> bool {
        left % 50 == 0
    }

    fn apply_effect_tick(&self, c: &mut EffectCtx, amp: u8) -> bool {
        let r = 6.0 * (amp as f64 + 1.0).min(3.0);
        c.cmd(Cmd::edit_mobs(move |cx| {
            let area = cx.player.bbox().inflate(DVec3::splat(r));
            let mut fresh = false;
            for m in cx.mobs.list.iter_mut().filter(|m| m.alive() && m.bbox().intersects(&area)) {
                fresh |= m.glow == 0;
                m.glow = 60;
            }
            if fresh {
                cx.edits.lv.sound_at(cx.player.pos, &format!("{NS}effect.vision"), 1.0, 1.0);
            }
        }));
        true
    }
}

/// ArdentHeatEffect：到时间给饥饿 30 秒。
struct Heat;

impl MobEffect for Heat {
    fn should_apply_effect_tick_this_tick(&self, left: i32, _: u8) -> bool {
        left <= 1
    }

    fn apply_effect_tick(&self, c: &mut EffectCtx, _: u8) -> bool {
        c.cmd(Cmd::Potion(Effect::Hunger, 600, 0));
        true
    }
}

/// 没穿护甲撞碎石头的次数，每 5 次扣 1 血；键是名字。
type Bumps = Arc<Mutex<std::collections::HashMap<String, u32>>>;

/// 疾跑时撞碎面前 3×3 的石头（ardent_heat_breakable，掉东西），饿 1.2；随便磨一件护甲 1 点，没穿甲每 5 下扣 1 血。
fn ram(cx: &mut EditCx, bumps: &Bumps) {
    let f = from_yaw(cx.player.y_rot);
    let mid = cx.player.pos.floor().as_ivec3() + vec(f);
    let mut broke = false;
    for y in 0..=2 {
        for d in -1..=1 {
            let q = mid + IVec3::Y * y + vec(cw(f)) * d;
            let id = cx.edits.get(q);
            if id != AIR && reg().tag(id, &format!("{NS}ardent_heat_breakable")) {
                cx.edits.destroy(q, id, None, true);
                broke = true;
            }
        }
    }
    if !broke {
        return;
    }
    cx.cmds.push(Cmd::Exhaust(1.2));
    let worn: Vec<usize> = (0..4).filter(|&k| cx.items.armor[k].is_some()).collect();
    if worn.is_empty() {
        let mut b = bumps.lock().unwrap_or_else(PoisonError::into_inner);
        let n = b.entry(cx.player.name.clone()).or_default();
        *n += 1;
        if *n >= 5 {
            *n -= 5;
            cx.cmds.push(Cmd::Damage(1.0));
        }
        return;
    }
    let k = worn[cx.edits.lv.int(worn.len() as i32) as usize];
    if let Some(a) = cx.items.armor[k].clone().filter(|a| a.durability() > 0) {
        cx.items.armor[k] = cx.edits.lv.wear(a, 1);
        if cx.items.armor[k].is_none() {
            cx.edits.lv.sound_at(cx.player.pos, "entity.item.break", 1.0, 1.0);
        }
    }
}

/// 蹲着，而且脚或头在草丛里（熟了的庄稼、`grass_stealth_plants`）。
fn in_grass(p: &Player, ctx: &Ctx) -> bool {
    p.keys.shift && {
        let feet = p.pos.floor().as_ivec3();
        [feet, eye(p).floor().as_ivec3()].into_iter().any(|q| {
            let id = ctx.block(q);
            reg().tag(id, &format!("{NS}grass_stealth_plants")) || ripe(id)
        })
    }
}

/// CropBlock.isMaxAge。
fn ripe(id: modapi::BlockId) -> bool {
    let b = reg().block(id);
    b.is("CropBlock") && kind(id) == K::None && b.props.iter().find(|p| p.name == "age").is_some_and(|p| num(id, "age") as usize + 1 == p.values.len())
}

#[derive(Clone, Copy)]
struct Fx {
    stealth: Effect,
    mary: Effect,
    heat: Effect,
}

/// 每刻：炽热撞石头，草丛里藏起来，血腥玛丽回血。
fn tick(fx: Fx, ev: &PlayerTick, ctx: &mut Ctx, kills: &Kills, bumps: &Bumps) {
    let p = ev.actor.player;
    if p.vitals.has(fx.heat) {
        // EffectEvent.onPlayerTick：饿透了就没了，换成 30 秒饥饿
        if p.vitals.food <= 0 && p.vitals.saturation <= 0.01 {
            ctx.cmd(Cmd::RemoveEffect(fx.heat));
            ctx.cmd(Cmd::Potion(Effect::Hunger, 600, 0));
        } else if p.sprinting {
            let b = bumps.clone();
            ctx.cmd(Cmd::edit(move |cx| ram(cx, &b)));
        }
    }
    // GrassStealthEffect / ChangeTargetEvent：蹲在草丛里，盯着自己的都放手
    let hide = p.vitals.has(fx.stealth) && in_grass(p, ctx);
    if hide != p.hidden {
        ctx.cmd(Cmd::Hide(hide));
    }
    if hide {
        if ev.tick % 10 == 0 {
            ctx.cmd(Cmd::Exhaust(0.1));
        }
        ctx.cmd(Cmd::edit_mobs(|cx| {
            let area = cx.player.bbox().inflate(DVec3::splat(32.0));
            for m in cx.mobs.list.iter_mut().filter(|m| m.target == cx.id && m.bbox().intersects(&area)) {
                m.target = 0;
            }
        }));
    }
    if p.vitals.has(fx.mary) && !kills.lock().unwrap_or_else(PoisonError::into_inner).is_empty() {
        let kills = kills.clone();
        ctx.cmd(Cmd::edit_mobs(move |cx| {
            let mut n = 0.0;
            kills.lock().unwrap_or_else(PoisonError::into_inner).retain(|k| {
                let mine = k.0 == cx.id;
                n += if mine { k.1 } else { 0.0 };
                !mine
            });
            if n > 0.0 {
                cx.cmds.push(Cmd::SetHealth(cx.player.vitals.health + n));
            }
        }));
    }
}

/// 刚被玩家打死的：(谁打的, 回多少血)。没人认领的一多就清掉。
type Kills = Arc<Mutex<Vec<(u32, f32)>>>;

pub fn register(r: &mut Registrar) {
    // ModEffects
    let good = |color: u32| MobEffectProps::of(MobEffectCategory::Beneficial, color);
    let plain = |color: u32| MobEffectProps::of(MobEffectCategory::Neutral, color);
    let add = ModifierOperation::AddValue;
    let attr = |n: &str| PlayerAttribute::from_id(n).expect("写死的属性名");
    r.mob_effect("slightly_tipsy", plain(0xFFD94A), Still);
    r.mob_effect("high_heels", good(0xE85BAA).attribute_modifier(attr("minecraft:step_height"), 0.5, add), Still);
    let stealth = r.mob_effect("grass_stealth", good(0x71BDE7), Still);
    r.mob_effect("vision", good(0x408997), Vision);
    let mary = r.mob_effect("bloody_mary", good(0xF73A36), Still);
    let heat = r.mob_effect("ardent_heat", good(0xFF6B35), Heat);
    r.mob_effect("long_reach", good(0x8B6914).attribute_modifier(attr("minecraft:block_interaction_range"), 3.0, add).attribute_modifier(attr("minecraft:entity_interaction_range"), 3.0, add), Still);
    r.mob_effect("tomb_raider", good(0xDAA520), Still);
    r.mob_effect("xp_drain", good(0x7CFC00), Still);
    r.mob_effect("upside_down", plain(0x9B59B6), Once(upside_down));
    r.mob_effect("zenith", good(0x87CEEB), Once(zenith));
    r.mob_effect("shriek_attack", good(0x0D4C4A), Once(shriek));

    let fx = Fx { stealth, mary, heat };
    let (kills, bumps) = (Kills::default(), Bumps::default());
    let dead = kills.clone();
    // EffectEvent.onLivingDeath：打死的回它血量上限的 1/3（取整）
    r.on::<LivingDeath>(Prio::Last, move |ev, _| {
        if let (Living::Mob(m), DeathSource::Mob { by_player: true }, false) = (&ev.entity, ev.source, ev.cancel) {
            let mut l = dead.lock().unwrap_or_else(PoisonError::into_inner);
            if l.len() > 256 {
                l.clear();
            }
            l.push((m.attacker, (m.max_hp() / 3.0).floor()));
        }
    });
    r.on::<PlayerTick>(Prio::Normal, move |ev, ctx| tick(fx, ev, ctx, &kills, &bumps));
}
