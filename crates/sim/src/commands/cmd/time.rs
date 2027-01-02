//! 移植 Horizon 833aa39ae，crates/horizon-gameplay/src/commands/time.rs 和
//! crates/horizon-client/src/game/administration/commands/command_host/time.rs。
//! 改用引擎共用的钟；缺省钟不存在时按 26.3 报维度类型名。
//! `time`，照抄原版 26.3 `TimeCommand`、`world/clock/ServerClockManager`、`data/minecraft/timeline/*.json`。
//! 两个钟：主世界的就是引擎的时刻，末地的在 `clock.rs`。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::clock::{Clock, OVERWORLD, THE_END};
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::nbt::Tag;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};

const DAY: i64 = 24000;
/// 主世界的时间标记在一天里的刻数（`timeline/*.json`）。后两个补全里没有（`show_in_commands`），照样能用。末地没有标记。
const MARKERS: [(&str, i64); 6] = [
    ("minecraft:day", 1000),
    ("minecraft:noon", 6000),
    ("minecraft:night", 13000),
    ("minecraft:midnight", 18000),
    ("minecraft:wake_up_from_sleep", 0),
    ("minecraft:roll_village_siege", 18000),
];
/// 时间线和它的周期，都是主世界的。
const TIMELINES: [(&str, i64); 3] = [("minecraft:day", DAY), ("minecraft:moon", 8 * DAY), ("minecraft:villager_schedule", DAY)];

/// 命令的参数用到的注册表：(名字, 里面全部的 id)。
type Names = (&'static str, &'static [&'static str]);
const TIMELINE: Names = ("minecraft:timeline", &[TIMELINES[0].0, TIMELINES[1].0, TIMELINES[2].0]);
const WORLD_CLOCK: Names = ("minecraft:world_clock", &[OVERWORLD, THE_END]);

/// [`Ty::Resource`] 列得出名字的注册表；客户端照名字找回来。
pub fn registry_names(registry: &str) -> Option<Names> {
    [TIMELINE, WORLD_CLOCK].into_iter().find(|n| n.0 == registry)
}

/// `addClockNodes`
fn clock_nodes(n: Node) -> Node {
    let line = Ty::Resource(TIMELINE.0, TIMELINE.1);
    let mut query = lit("query").then(lit("time").run(query));
    if n.name == "time" {
        query = query.then(lit("gametime").run(game_time));
    }
    n.then(lit("set").then(arg("time", Ty::Time(0)).run(set)).then(arg("timemarker", Ty::Id).run(set_marker)))
        .then(lit("add").then(arg("time", Ty::Time(i32::MIN)).run(add)))
        .then(query.then(arg("timeline", line).run(timeline).then(lit("repetition").run(timeline))))
        .then(lit("pause").run(pause))
        .then(lit("resume").run(pause))
        .then(lit("rate").then(arg("rate", Ty::Float(1e-5, 1000.0)).run(rate)))
}

pub fn node() -> Node {
    let clock = arg("clock", Ty::Resource(WORLD_CLOCK.0, WORLD_CLOCK.1));
    clock_nodes(lit("time")).then(lit("of").then(clock_nodes(clock)))
}

/// `wrapTime`
fn wrap(t: i64) -> i32 {
    (t % i32::MAX as i64) as i32
}

fn which(c: &Ctx, a: &Args) -> Res<&'static str> {
    clock_of(a.opt_str("clock"), &c.host.level().kind)
}

fn clock_of(explicit: Option<&str>, kind: &::world::dimension::DimensionType) -> Res<&'static str> {
    match explicit.or_else(|| kind.default_clock.as_ref().map(|clock| clock.as_str())) {
        Some(THE_END) => Ok(THE_END),
        Some(OVERWORLD) => Ok(OVERWORLD),
        Some(id) => Err(err("argument.resource.not_found", &[id, WORLD_CLOCK.0])),
        None => Err(err("commands.time.no_default_clock", &[kind.id.as_str()])),
    }
}

#[test]
fn explicit_clock_precedes_the_dimension_default() {
    let mut kind = ::world::dimension::DimensionType::overworld();
    assert_eq!(clock_of(Some(THE_END), &kind).unwrap(), THE_END);
    assert_eq!(clock_of(None, &kind).unwrap(), OVERWORLD);
    kind.default_clock = None;
    assert_eq!(clock_of(Some(OVERWORLD), &kind).unwrap(), OVERWORLD);
    assert_eq!(clock_of(None, &kind).unwrap_err().key(), Some("commands.time.no_default_clock"));
}

fn state<'a>(c: &'a mut Ctx, clock: &str) -> &'a mut Clock {
    if clock == THE_END { &mut c.cmds.clocks.the_end } else { &mut c.cmds.clocks.overworld }
}

fn ticks(c: &Ctx, clock: &str) -> i64 {
    if clock == THE_END { c.cmds.clocks.the_end.ticks } else { c.host.clock() }
}

/// 拨到 `t`；`exact` 为真时不满一刻的部分也归零。
fn turn(c: &mut Ctx, clock: &str, t: i64, exact: bool) {
    if clock != THE_END {
        return c.host.set_clock(t);
    }
    let k = &mut c.cmds.clocks.the_end;
    k.ticks = t;
    if exact {
        k.partial = 0.0;
    }
}

fn set(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (clock, t) = (which(c, a)?, a.int("time")?);
    if ticks(c, clock) == t as i64 {
        return Err(err("commands.time.set.already_at_time", &[clock, &t.to_string()]));
    }
    turn(c, clock, t as i64, true);
    c.success(s, "commands.time.set.absolute", &[clock, &t.to_string()]);
    Ok(t)
}

/// `moveToTimeMarker`：往后走到下一次。
fn set_marker(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (clock, id) = (which(c, a)?, a.str("timemarker")?);
    let Some((_, at)) = MARKERS.iter().find(|m| m.0 == id && clock == OVERWORLD) else {
        return Err(err("commands.time.no_time_marker_found", &[id, clock]));
    };
    let now = ticks(c, clock);
    let left = (at - now).rem_euclid(DAY);
    if left == 0 {
        return Err(err("commands.time.set.already_at_time_marker", &[clock, id]));
    }
    turn(c, clock, now + left, true);
    c.success(s, "commands.time.set.time_marker", &[clock, id]);
    Ok(wrap(now + left))
}

fn add(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let clock = which(c, a)?;
    let t = (ticks(c, clock) + a.int("time")? as i64).max(0);
    turn(c, clock, t, false);
    c.success(s, "commands.time.set.absolute", &[clock, &t.to_string()]);
    Ok(wrap(t))
}

fn query(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let clock = which(c, a)?;
    let t = ticks(c, clock);
    c.success(s, "commands.time.query.absolute", &[clock, &t.to_string()]);
    Ok(wrap(t))
}

fn game_time(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let t = c.time() as i64;
    c.success(s, "commands.time.query.gametime", &[&t.to_string()]);
    Ok(wrap(t))
}

fn timeline(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (clock, id) = (which(c, a)?, a.str("timeline")?);
    let Some((_, period)) = TIMELINES.iter().find(|t| t.0 == id && clock == OVERWORLD) else {
        return Err(err("commands.time.wrong_timeline_for_clock", &[id, clock]));
    };
    let t = ticks(c, clock);
    let (key, v) = if a.has("repetition") {
        ("commands.time.query.timeline.repetitions", t.div_euclid(*period))
    } else {
        ("commands.time.query.timeline", t.rem_euclid(*period))
    };
    c.success(s, key, &[id, &v.to_string()]);
    Ok(wrap(v))
}

/// `pause`、`resume`
fn pause(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (clock, on) = (which(c, a)?, a.has("pause"));
    if std::mem::replace(&mut state(c, clock).paused, on) == on {
        return Err(err(if on { "commands.time.pause.already_paused" } else { "commands.time.pause.already_running" }, &[clock]));
    }
    c.cmds.sync_clock(c.host);
    c.success(s, if on { "commands.time.pause" } else { "commands.time.resume" }, &[clock]);
    Ok(1)
}

fn rate(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (clock, rate) = (which(c, a)?, a.num("rate")? as f32);
    let shown = Tag::Float(rate).to_string();
    let shown = shown.trim_end_matches('f');
    if std::mem::replace(&mut state(c, clock).rate, rate) == rate {
        return Err(err("commands.time.rate.already_same", &[clock, shown]));
    }
    c.cmds.sync_clock(c.host);
    c.success(s, "commands.time.rate", &[clock, shown]);
    Ok(1)
}
