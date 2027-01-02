//! 改玩家和实体的命令：`give`、`clear`、`teleport`（`tp`）、`gamemode`、`effect`，照抄原版 26.3 `GiveCommand`、
//! `ClearInventoryCommands`、`TeleportCommand`、`GameModeCommand`、`EffectCommands`。
//! 参考 Horizon 833aa39ae 的 `command_host/effects.rs`、`execute.rs`（`crates/horizon-client/src/game/administration/commands` 下）。
//! 改动：效果在 `Ctx::beside` 内直接读写目标，回命令源世界按原有规则汇报。

use super::{Res, spawnable};
use crate::commands::args::Ty;
use crate::commands::coords::{Anchor, Coords, Turn, anchored, look, wrap};
use crate::commands::entity::{self, EntityId};
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, To, arg, lit};
use crate::commands::{ALL_SLOTS, err, err_with};
use crate::effect::MobEffectInstance;
use crate::gamerules::Rule;
use crate::hooks::command::Text;
use crate::item::take;
use crate::level::Event;
use crate::player::GameMode;
use glam::{BVec3, DVec3};

/// `infinite`：引擎的效果没有不会停的，用能写的最长时间（三年多）。
const FOREVER: i32 = i32::MAX;

pub fn nodes() -> Vec<Node> {
    let facing = lit("facing")
        .then(lit("entity").then(arg("facingEntity", Ty::ENTITY).run(tp_pos).then(arg("facingAnchor", Ty::Anchor).run(tp_pos))))
        .then(arg("facingLocation", Ty::Vec3).run(tp_pos));
    let amplifier = || arg("amplifier", Ty::Int(0, 255)).run(give_effect).then(arg("hideParticles", Ty::Bool).run(give_effect));
    vec![
        lit("give").then(arg("targets", Ty::PLAYERS).then(arg("item", Ty::Item).run(give).then(arg("count", Ty::Int(1, i32::MAX)).run(give)))),
        lit("clear").run(clear).then(
            arg("targets", Ty::PLAYERS).run(clear).then(arg("item", Ty::ItemTest).run(clear).then(arg("maxCount", Ty::Int(0, i32::MAX)).run(clear))),
        ),
        lit("teleport")
            .then(arg("location", Ty::Vec3).run(tp_pos))
            .then(arg("destination", Ty::ENTITY).run(tp_entity))
            .then(
                arg("targets", Ty::ENTITIES)
                    .then(arg("location", Ty::Vec3).run(tp_pos).then(arg("rotation", Ty::Rotation).run(tp_pos)).then(facing))
                    .then(arg("destination", Ty::ENTITY).run(tp_entity)),
            ),
        lit("tp").to(To::Command("teleport")),
        lit("gamemode").then(arg("gamemode", Ty::GameMode).run(gamemode).then(arg("target", Ty::PLAYERS).run(gamemode))),
        lit("effect")
            .then(lit("clear").run(clear_effect).then(arg("targets", Ty::ENTITIES).run(clear_effect).then(arg("effect", Ty::Effect).run(clear_effect))))
            .then(lit("give").then(arg("targets", Ty::ENTITIES).then(
                arg("effect", Ty::Effect)
                    .run(give_effect)
                    .then(arg("seconds", Ty::Int(1, 1_000_000)).run(give_effect).then(amplifier()))
                    .then(lit("infinite").run(give_effect).then(amplifier())),
            ))),
    ]
}

// ---------------- 物品 ----------------

/// 放进玩家的物品栏，放不下的掉在脚下。
pub(in crate::commands) fn hand_over(c: &mut Ctx, stack: crate::item::Stack) {
    let rest = c.host.give(stack.clone());
    let pos = c.host.player().pos;
    let lv = c.host.level_mut();
    match stack.with(rest) {
        None => {
            let pitch = ((lv.float() - lv.float()) * 0.7 + 1.0) * 2.0;
            lv.sound_at(pos, "entity.item.pickup", 0.2, pitch);
        }
        Some(stack) => lv.events.push(Event::Throw { pos: pos + DVec3::Y * 0.5, vel: DVec3::ZERO, stack }),
    }
}

fn give(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players(s, a.target("targets")?)?;
    let item = a.item("item")?;
    let one = item.create(1)?;
    let name = item.shown(c.host);
    let count = a.opt_int("count").unwrap_or(1);
    let max = one.clone().map_or(1, |o| o.max().max(1) as i32);
    if count > max * 100 {
        return Err(err_with("commands.give.failed.toomanyitems", texts![max * 100, name]));
    }
    // 给空气：照样报成功，什么也没有
    let tally = c.each(&who, |c| {
        let mut left = if one.is_some() { count } else { 0 };
        while left > 0 {
            let n = left.min(max);
            left -= n;
            hand_over(c, item.stack(n as u8));
        }
        Ok(1)
    })?;
    tally.send(c, s, None, ["commands.give.success.single", "commands.give.success.multiple"], |who, _| texts![count, &name, who])
}

/// `Inventory.clearOrCountMatchingItems`
fn clear(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players_or_self(s, a, "targets")?;
    let max = a.opt_int("maxCount");
    let tally = c.each(&who, |c| {
        let mut n = 0;
        for i in 0..ALL_SLOTS {
            let mut slot = c.host.slot(i);
            let Some(stack) = slot.clone().filter(|x| a.opt_item_test("item").is_none_or(|t| t.has(x))) else { continue };
            let k = match max {
                Some(m) if m > 0 => (m - n).min(stack.count as i32),
                _ => stack.count as i32,
            };
            n += k;
            if max != Some(0) && k > 0 {
                take(&mut slot, k as u8);
                c.host.set_slot(i, slot);
            }
        }
        Ok(n)
    })?;
    if tally.none() {
        return Err(match who.as_slice() {
            [one] => err_with("clear.failed.single", vec![c.name(*one)]),
            many => err("clear.failed.multiple", &[&many.len().to_string()]),
        });
    }
    let keys = if max == Some(0) {
        ["commands.clear.test.single", "commands.clear.test.multiple"]
    } else {
        ["commands.clear.success.single", "commands.clear.success.multiple"]
    };
    tally.send(c, s, None, keys, |who, total| texts![total, who])
}

// ---------------- 传送 ----------------

/// 原版 26.3 的 performTeleport 只折回传给实体的角度，calculateAbsolute 加回基准以后才截俯仰。
fn teleport_pitch(was: f32, now: f32, to: f32, relative: bool) -> f32 {
    let pitch = if relative { now + wrap(to - was) } else { wrap(to) };
    pitch.clamp(-90.0, 90.0)
}

/// `performTeleport`。`keep`：这几个方向写的是相对坐标，速度留着；`rot` 没写时朝向不变，`rel` = 偏航、俯仰写的是不是相对的。
pub(super) fn move_to(c: &mut Ctx, e: EntityId, pos: DVec3, keep: BVec3, rot: Option<(f32, f32)>, rel: [bool; 2]) -> Res<()> {
    if !spawnable(pos.floor()) {
        return Err(err("commands.teleport.invalidPosition", &[]));
    }
    // Entity.teleport：骑着的先下来
    c.cmds.dismount(c.host, e, false);
    if e.is_player() {
        // ServerPlayer.teleportTo（resetCamera）
        c.on(e, |c| c.cmds.watch_from(c.host, None))?;
    }
    // 没在滑翔的竖直速度清掉
    let slow = |v: DVec3, glide: bool| DVec3::select(keep & BVec3::new(true, glide, true), v, DVec3::ZERO);
    match e {
        EntityId::Player(_) => c.on(e, |c| {
            // ServerPlayer.teleportTo：相对量取自睡下的位置和朝向，加在起床后的位置和朝向上。
            let p = c.host.player();
            let (before, was) = (p.pos, [p.y_rot, p.x_rot]);
            c.host.wake_for_teleport();
            let p = c.host.player_mut();
            let pos = DVec3::select(keep & p.pos.cmpne(before), p.pos + (pos - before), pos);
            let glide = p.gliding > 0;
            (p.pos, p.old_pos, p.fall_distance) = (pos, pos, 0.0);
            p.delta = slow(p.delta, glide);
            p.on_ground |= !glide;
            let mut turn = Turn::KEEP;
            if let Some((yaw, pitch)) = rot {
                let facing = if rel[0] { p.y_rot + wrap(yaw - was[0]) } else { yaw };
                (p.y_rot, p.x_rot) = (wrap(facing), teleport_pitch(was[1], p.x_rot, pitch, rel[1]));
                (p.y_head_rot, p.y_head_rot_o) = (p.y_rot, p.y_rot);
                // 相对的说差多少
                turn = Turn::to([p.y_rot, p.x_rot]);
                for (axis, to) in [yaw, pitch].into_iter().enumerate().filter(|a| rel[a.0]) {
                    turn.0[axis] = (true, wrap(to - was[axis]));
                }
            }
            c.host.teleported(turn);
        })?,
        EntityId::Item(id) => {
            if let Some(mut v) = c.host.item(id) {
                (v.pos, v.vel) = (pos, slow(v.vel, false));
                c.host.set_item(&v);
            }
        }
        EntityId::Thing(id) => {
            if let Some(t) = c.cmds.thing_mut(id) {
                t.pos = pos;
                if let Some((yaw, pitch)) = rot {
                    (t.yaw, t.pitch) = (wrap(yaw), teleport_pitch(t.pitch, t.pitch, pitch, rel[1]));
                }
            }
        }
        EntityId::Mob(id) => c.host.with_mobs(&mut |mobs, _| {
            let Some(i) = mobs.find(id) else { return };
            let m = &mut mobs.list[i];
            (m.pos, m.old, m.fall, m.on, m.on_ground) = (pos, pos, 0.0, 0, true);
            m.vel = slow(m.vel, false);
            if let Some((yaw, pitch)) = rot {
                (m.yaw, m.yaw_o, m.head, m.head_o) = (wrap(yaw), wrap(yaw), wrap(yaw), wrap(yaw));
                let pitch = teleport_pitch(m.pitch, m.pitch, pitch, rel[1]);
                (m.pitch, m.pitch_o) = (pitch, pitch);
            }
            m.stop();
        }),
    }
    // 骑着它的一起过去
    c.cmds.place(c.host);
    Ok(())
}

/// `Entity.forceSetRotation`、`Entity.lookAt`：只转不动。
pub(super) fn turn(c: &mut Ctx, e: EntityId, (yaw, pitch): (f32, f32), how: crate::commands::Rotation) {
    let pitch = pitch.clamp(-90.0, 90.0);
    match e {
        EntityId::Player(_) => c.on_here(e, |c| {
            let p = c.host.player_mut();
            (p.y_rot, p.x_rot) = (yaw, pitch);
            (p.y_head_rot, p.y_head_rot_o) = (yaw, yaw);
            c.host.rotated(how);
        }),
        EntityId::Mob(id) => c.host.with_mobs(&mut |mobs, _| {
            let Some(i) = mobs.find(id) else { return };
            let m = &mut mobs.list[i];
            (m.yaw, m.yaw_o, m.head, m.head_o) = (yaw, yaw, yaw, yaw);
            (m.pitch, m.pitch_o) = (pitch, pitch);
        }),
        EntityId::Thing(id) => {
            if let Some(t) = c.cmds.thing_mut(id) {
                (t.yaw, t.pitch) = (yaw, pitch);
            }
        }
        // 掉落物没有朝向
        EntityId::Item(_) => {}
    }
}

fn tp_pos(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let to = a.coords("location")?;
    let pos = to.pos(s, c.host);
    let list = c.entities_or_self(s, a, "targets")?;
    c.all_in(c.host.level().dimension, &list)?;
    let rot = a.opt_coords("rotation").map(|r| r.rotation(s));
    // 坐标里先俯仰后偏航
    let rel = match a.opt_coords("rotation") {
        Some(Coords::World(v)) => [v[1].0, v[0].0],
        _ => [false; 2],
    };
    // LookAt.LookAtEntity 没写锚点时看脚
    let looked = match (a.opt_target("facingEntity"), a.opt_coords("facingLocation")) {
        (Some(t), _) => Some((c.entity(s, t)?, a.opt_anchor("facingAnchor").unwrap_or(Anchor::Feet))),
        _ => None,
    };
    let point = a.opt_coords("facingLocation").map(|p| p.pos(s, c.host));
    let keep = match to {
        Coords::World(v) => BVec3::new(v[0].0, v[1].0, v[2].0),
        Coords::Local(..) => BVec3::TRUE,
    };
    let mut tally = Tally::default();
    for e in list {
        move_to(c, e, pos, keep, rot, rel)?;
        // LookAt.perform：挪过去以后，从来源的锚点那里看
        let target = if let Some((id, anchor)) = looked {
            c.beside(id, |c| Ok(entity::get(c.cmds, c.host, id).map(|t| anchored(&t, anchor))))?
        } else {
            point
        };
        if let (Some(target), Some(me)) = (target, entity::get(c.cmds, c.host, e)) {
            let r = look(anchored(&me, s.anchor), target);
            let how = crate::commands::Rotation::Look { eyes: s.anchor == Anchor::Eyes, at: target, target: looked.map(|(id, a)| (id, a == Anchor::Eyes)) };
            turn(c, e, r, how);
        }
        tally.add(Who::Entity(e), 1);
    }
    let at = pos.to_array().map(|v| format!("{v:.6}"));
    let keys = ["commands.teleport.success.location.single", "commands.teleport.success.location.multiple"];
    tally.send(c, s, None, keys, |who, _| std::iter::once(who.clone()).chain(at.iter().map(Text::from)).collect())
}

fn tp_entity(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let list = c.entities_or_self(s, a, "targets")?;
    let to = c.entity(s, a.target("destination")?)?;
    let here = c.host.level().dimension;
    c.all_in(here, &list)?;
    c.all_in(here, &[to])?;
    let mut tally = Tally::default();
    for e in list {
        if let Some(t) = entity::get(c.cmds, c.host, to) {
            move_to(c, e, t.pos, BVec3::FALSE, Some((t.yaw, t.pitch)), [false; 2])?;
        }
        tally.add(Who::Entity(e), 1);
    }
    let dest = c.name(to);
    let keys = ["commands.teleport.success.entity.single", "commands.teleport.success.entity.multiple"];
    tally.send(c, s, None, keys, |who, _| texts![who, &dest])
}

// ---------------- 模式 ----------------

fn gamemode(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players_or_self(s, a, "target")?;
    let mode = a.mode("gamemode")?;
    let name = match mode {
        GameMode::Survival => "gameMode.survival",
        GameMode::Creative => "gameMode.creative",
        GameMode::Spectator => "gameMode.spectator",
    };
    let name = Text::key(name);
    let tell = c.host.level().game_rules.on(Rule::SEND_COMMAND_FEEDBACK);
    // 返回的是模式变了的有几个
    let mut n = 0;
    for e in who {
        let changed = c.on(e, |c| {
            if c.host.player().mode == mode {
                return false;
            }
            if mode == GameMode::Spectator {
                // ServerPlayer.setGameMode
                c.cmds.dismount(c.host, e, true);
            }
            c.host.player_mut().set_mode(mode);
            if s.entity != Some(e) && tell {
                c.host.message(Text::with("gameMode.changed", texts![&name]));
            }
            true
        })?;
        if !changed {
            continue;
        }
        n += 1;
        if s.entity == Some(e) {
            c.success_with(s, "commands.gamemode.success.self", texts![&name]);
        } else {
            let who = c.name(e);
            c.success_with(s, "commands.gamemode.success.other", texts![who, &name]);
        }
    }
    Ok(n)
}

// ---------------- 效果 ----------------

fn effects_of(c: &Ctx, e: EntityId) -> Option<Vec<MobEffectInstance>> {
    match e {
        EntityId::Player(n) => c.host.body(n).map(|p| p.vitals.effects.iter().map(|x| MobEffectInstance::new(x.0, x.1, x.2)).collect()),
        EntityId::Mob(id) => c.host.mobs().get(id).map(|m| m.effects.clone()),
        EntityId::Item(_) | EntityId::Thing(_) => None,
    }
}

fn give_effect(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let effect = a.effect("effect")?;
    // computeDurationInTicks：瞬时效果的秒数当刻数用，没写是 1 刻
    let (unit, own) = if crate::effect::is_instantaneous(effect) { (1, 1) } else { (20, 600) };
    let ticks = if a.has("infinite") { FOREVER } else { a.opt_int("seconds").map_or(own, |v| v * unit) };
    let show = !a.opt_bool("hideParticles").unwrap_or(false);
    let new = MobEffectInstance::new(effect, ticks, a.opt_int("amplifier").unwrap_or(0) as u8).visible(show).show_icon(show);
    let mut tally = Tally::default();
    for e in c.entities(s, a.target("targets")?)? {
        // 不是活物的不算（`instanceof LivingEntity`）
        if matches!(e, EntityId::Item(_) | EntityId::Thing(_)) {
            continue;
        }
        let (who, changed) = c.beside(e, |c| {
            let Some(effects) = effects_of(c, e) else { return Ok((Who::Entity(e), false)) };
            // LivingEntity.addEffect 返回有没有变
            let old = effects.into_iter().find(|x| x.effect == effect);
            let changed = old.is_none_or(|o| new.amplifier > o.amplifier || new.amplifier == o.amplifier && new.duration > o.duration);
            let who = if changed { Who::Shown(c.name(e)) } else { Who::Entity(e) };
            match e {
                EntityId::Player(n) => {
                    if let Some(p) = c.host.body_mut(n) {
                        p.add_effect(new);
                    }
                }
                EntityId::Mob(id) => c.host.with_mobs(&mut |mobs, v| mobs.give_effect(v, id, new)),
                EntityId::Item(_) | EntityId::Thing(_) => {}
            }
            Ok((who, changed))
        })?;
        tally.add(who, changed as i32);
    }
    let name = Text::key(effect.key());
    let time = if ticks == FOREVER { 0 } else { ticks / 20 };
    let keys = ["commands.effect.give.success.single", "commands.effect.give.success.multiple"];
    tally.send(c, s, Some("commands.effect.give.failed"), keys, |who, _| texts![&name, who, time])
}

fn clear_effect(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let only = a.opt_effect("effect");
    let mut tally = Tally::default();
    for e in c.entities_or_self(s, a, "targets")? {
        if matches!(e, EntityId::Item(_) | EntityId::Thing(_)) {
            continue;
        }
        let (who, changed) = c.beside(e, |c| {
            let gone: Vec<_> = effects_of(c, e).unwrap_or_default().into_iter().map(|x| x.effect).filter(|x| only.is_none_or(|o| o == *x)).collect();
            let changed = !gone.is_empty();
            let who = if changed { Who::Shown(c.name(e)) } else { Who::Entity(e) };
            for x in gone {
                match e {
                    EntityId::Player(n) => {
                        if let Some(p) = c.host.body_mut(n) {
                            p.remove_effect(x);
                        }
                    }
                    EntityId::Mob(id) => c.host.with_mobs(&mut |mobs, _| {
                        if let Some(i) = mobs.find(id) {
                            mobs.list[i].effects.retain(|y| y.effect != x);
                        }
                    }),
                    EntityId::Item(_) | EntityId::Thing(_) => {}
                }
            }
            Ok((who, changed))
        })?;
        tally.add(who, changed as i32);
    }
    match only {
        Some(e) => {
            let name = Text::key(e.key());
            let keys = ["commands.effect.clear.specific.success.single", "commands.effect.clear.specific.success.multiple"];
            tally.send(c, s, Some("commands.effect.clear.specific.failed"), keys, |who, _| texts![&name, who])
        }
        None => {
            let keys = ["commands.effect.clear.everything.success.single", "commands.effect.clear.everything.success.multiple"];
            tally.send(c, s, Some("commands.effect.clear.everything.failed"), keys, |who, _| vec![who.clone()])
        }
    }
}
