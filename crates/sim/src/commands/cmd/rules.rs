//! 改世界规则的命令：`gamerule`、`difficulty`、`defaultgamemode`、`seed`、`tick`、`setworldspawn`、`spawnpoint`，照抄原版 26.3
//! `GameRuleCommand`、`DifficultyCommand`、`DefaultGameModeCommands`、`SeedCommand`、`TickCommand`、`SetWorldSpawnCommand`、
//! `SetSpawnCommand`（openspec 变更 commands-rules）。
//! 改动：规则、难度、刻速在 `Level` 里（`gamerules.rs`、`tickrate.rs`）。

use super::{Res, spawnable};
use crate::commands::args::Ty;
use crate::commands::exec::{Ctx, Run};
use crate::commands::nbt::java_fixed;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::err;
use crate::gamerules::{Difficulty, Kind, Rule, mode_name};
use crate::hooks::command::PermissionLevel;
use glam::IVec3;

pub fn nodes() -> Vec<Node> {
    use PermissionLevel::*;
    // 每条规则两个字面量：不带命名空间的和带 `minecraft:` 的
    let mut gamerule = lit("gamerule").level(Gamemasters);
    for r in Rule::all() {
        let value = match r.def().kind {
            Kind::Bool => Ty::Bool,
            Kind::Int(min, max) => Ty::Int(min, max),
        };
        let qualified: &'static str = Box::leak(format!("minecraft:{}", r.def().id).into_boxed_str());
        for name in [r.def().id, qualified] {
            gamerule = gamerule.then(lit(name).run(rule_query).then(arg("value", value).run(rule_set)));
        }
    }
    let rotation = |f: Run| arg("pos", Ty::BlockPos).run(f).then(arg("rotation", Ty::Rotation).run(f));
    vec![
        gamerule,
        lit("difficulty").level(Gamemasters).run(difficulty).then_all(Difficulty::ALL.map(|d| lit(d.name()).run(difficulty))),
        lit("defaultgamemode").level(Gamemasters).then(arg("gamemode", Ty::GameMode).run(default_mode)),
        // 单人时 `SeedCommand.register(dispatcher, false)`：谁都能用
        lit("seed").level(All).run(seed),
        lit("tick")
            .level(Admins)
            .then(lit("query").run(tick_query))
            .then(lit("rate").then(arg("rate", Ty::Float(1.0, 10000.0)).run(tick_rate)))
            .then(lit("step").run(tick_step).then(lit("stop").run(tick_step_stop)).then(arg("time", Ty::Time(1)).run(tick_step)))
            .then(lit("sprint").then(lit("stop").run(tick_sprint_stop)).then(arg("time", Ty::Time(1)).run(tick_sprint)))
            .then(lit("unfreeze").run(tick_freeze))
            .then(lit("freeze").run(tick_freeze)),
        lit("setworldspawn").level(Gamemasters).run(set_world_spawn).then(rotation(set_world_spawn)),
        lit("spawnpoint").level(Gamemasters).run(spawnpoint).then(arg("targets", Ty::PLAYERS).run(spawnpoint).then(rotation(spawnpoint))),
    ]
}

// ---------------- 游戏规则 ----------------

/// 这条命令说的是哪条规则：`gamerule` 后面那个字面量。
fn rule(a: &Args) -> Res<Rule> {
    a.lits.get(1).and_then(|n| Rule::find(n)).ok_or_else(|| err("command.failed", &[]))
}

fn rule_query(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let r = rule(a)?;
    let v = c.host.level().game_rules.get(r);
    c.success(s, "commands.gamerule.query", &[r.def().id, &r.text(v)]);
    Ok(v)
}

fn rule_set(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let r = rule(a)?;
    let v = match r.def().kind {
        Kind::Bool => a.bool("value")? as i32,
        Kind::Int(..) => a.int("value")?,
    };
    let text = r.text(v);
    let rules = &mut c.host.level_mut().game_rules;
    if rules.get(r) == v {
        return Err(err("commands.gamerule.not_set", &[r.def().id, &text]));
    }
    if !rules.set(r, v) {
        return Err(err("command.failed", &[]));
    }
    c.success(s, "commands.gamerule.set", &[r.def().id, &text]);
    Ok(v)
}

// ---------------- 难度、默认模式、种子 ----------------

fn difficulty(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let Some(to) = a.lits.get(1).and_then(|n| Difficulty::by_name(n)) else {
        let now = c.host.level().difficulty;
        let name = c.host.translate(now.key(), &[]);
        c.success(s, "commands.difficulty.query", &[&name]);
        return Ok(now.id());
    };
    let name = c.host.translate(to.key(), &[]);
    if c.host.level().difficulty == to {
        return Err(err("commands.difficulty.failure", &[&name]));
    }
    c.host.level_mut().difficulty = to;
    c.success(s, "commands.difficulty.success", &[&name]);
    Ok(0)
}

fn default_mode(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let mode = a.mode("gamemode")?;
    c.host.level_mut().default_mode = mode;
    // `GameType.getLongDisplayName`
    let name = c.host.translate(&format!("gameMode.{}", mode_name(mode)), &[]);
    c.success(s, "commands.defaultgamemode.success", &[&name]);
    // 单人时 `getForcedGameType` 是 null：在世界里的玩家不跟着改，`enforceGameTypeForPlayers` 是 0
    Ok(0)
}

fn seed(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let seed = c.host.level().seed as i64;
    c.success(s, "commands.seed.success", &[&seed.to_string()]);
    Ok(seed as i32)
}

// ---------------- 刻速 ----------------

/// `nanosToMilisString`
fn millis(nanos: u64) -> String {
    java_fixed((nanos as f32 / 1.0e6) as f64, 1)
}

fn tick_rate(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let rate = a.num("rate")? as f32;
    c.host.level_mut().tick.set_rate(rate);
    c.success(s, "commands.tick.rate.success", &[&java_fixed(rate as f64, 1)]);
    Ok(rate as i32)
}

fn tick_query(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let t = c.host.level().tick.clone();
    let (busy, rate) = (millis(t.average_nanos()), java_fixed(t.rate() as f64, 1));
    if t.is_sprinting() {
        c.success(s, "commands.tick.status.sprinting", &[]);
        c.success(s, "commands.tick.query.rate.sprinting", &[&rate, &busy]);
    } else {
        let status = if t.is_frozen() {
            "commands.tick.status.frozen"
        } else if t.nanos_per_tick() < t.average_nanos() {
            "commands.tick.status.lagging"
        } else {
            "commands.tick.status.running"
        };
        c.success(s, status, &[]);
        c.success(s, "commands.tick.query.rate.running", &[&rate, &busy, &millis(t.nanos_per_tick())]);
    }
    let samples = t.sorted_samples();
    let at = |f: f64| millis(samples[(samples.len() as f64 * f) as usize]);
    c.success(s, "commands.tick.query.percentiles", &[&millis(samples[samples.len() / 2]), &at(0.95), &at(0.99), &samples.len().to_string()]);
    Ok(t.rate() as i32)
}

fn tick_sprint(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    if c.host.level_mut().tick.request_sprint(a.int("time")?) {
        c.success(s, "commands.tick.sprint.stop.success", &[]);
    }
    c.success(s, "commands.tick.status.sprinting", &[]);
    Ok(1)
}

fn tick_freeze(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let freeze = a.has("freeze");
    let t = &mut c.host.level_mut().tick;
    if freeze {
        if t.is_sprinting() {
            t.stop_sprinting();
        }
        if t.is_stepping() {
            t.stop_stepping();
        }
    }
    t.set_frozen(freeze);
    c.success(s, if freeze { "commands.tick.status.frozen" } else { "commands.tick.status.running" }, &[]);
    Ok(freeze as i32)
}

fn tick_step(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let n = a.opt_int("time").unwrap_or(1);
    if !c.host.level_mut().tick.step_if_paused(n) {
        return Err(err("commands.tick.step.fail", &[]));
    }
    c.success(s, "commands.tick.step.success", &[&n.to_string()]);
    Ok(1)
}

fn tick_step_stop(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    if !c.host.level_mut().tick.stop_stepping() {
        return Err(err("commands.tick.step.stop.fail", &[]));
    }
    c.success(s, "commands.tick.step.stop.success", &[]);
    Ok(1)
}

fn tick_sprint_stop(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    if !c.host.level_mut().tick.stop_sprinting() {
        return Err(err("commands.tick.sprint.stop.fail", &[]));
    }
    c.success(s, "commands.tick.sprint.stop.success", &[]);
    Ok(1)
}

// ---------------- 出生点 ----------------

/// 位置和朝向：没写位置是执行处所在的方块，没写朝向是 0、0（`WorldCoordinates.ZERO_ROTATION`）。返回（位置、偏航、俯仰）。
fn place(c: &Ctx, s: &Source, a: &Args) -> Res<(IVec3, f32, f32)> {
    let pos = match a.opt_coords("pos") {
        // `BlockPosArgument.getSpawnablePos`
        Some(p) => {
            let p = p.block(s, c.host);
            if !spawnable(p.as_dvec3()) {
                return Err(err("argument.pos.outofbounds", &[]));
            }
            p
        }
        None => s.pos.floor().as_ivec3(),
    };
    let (yaw, pitch) = a.opt_coords("rotation").map_or((0.0, 0.0), |r| r.rotation(s));
    Ok((pos, yaw, pitch))
}

/// Java 的 `%s` 写浮点数：整数也带一位小数。
fn float(v: f32) -> String {
    if v.fract() == 0.0 && v.abs() < 1.0e7 { format!("{v:.1}") } else { v.to_string() }
}

fn set_world_spawn(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (p, yaw, pitch) = place(c, s, a)?;
    // `RespawnData.of`：偏航折到 ±180，俯仰夹到 ±90
    let (yaw, pitch) = (wrap_degrees(yaw), pitch.clamp(-90.0, 90.0));
    c.host.set_world_spawn(p, yaw, pitch);
    c.success(s, "commands.setworldspawn.success", &[&p.x.to_string(), &p.y.to_string(), &p.z.to_string(), &float(yaw), &float(pitch), "minecraft:overworld"]);
    Ok(1)
}

fn spawnpoint(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players_or_self(s, a, "targets")?;
    let (p, yaw, pitch) = place(c, s, a)?;
    let (yaw, pitch) = (wrap_degrees(yaw), pitch.clamp(-90.0, 90.0));
    let tally = c.each(&who, |c| {
        c.host.set_respawn(p, yaw, pitch);
        Ok(1)
    })?;
    let at = [p.x.to_string(), p.y.to_string(), p.z.to_string(), float(yaw), float(pitch), "minecraft:overworld".to_string()];
    let keys = ["commands.spawnpoint.success.single", "commands.spawnpoint.success.multiple"];
    tally.send(c, s, None, keys, |who, _| at.iter().cloned().chain([who.to_string()]).collect())
}

/// `Mth.wrapDegrees`
fn wrap_degrees(v: f32) -> f32 {
    let d = v % 360.0;
    if d >= 180.0 {
        d - 360.0
    } else if d < -180.0 {
        d + 360.0
    } else {
        d
    }
}
