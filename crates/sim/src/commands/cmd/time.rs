//! `time`，照抄原版 26.3 `TimeCommand`、`world/clock/ServerClockManager`、`data/minecraft/timeline/*.json`。只有主世界的钟；
//! `of`、`pause`、`resume`、`rate` 能解析，列为缺。

use super::{Res, never, undone};
use crate::commands::args::Ty;
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};

const CLOCK: &str = "minecraft:overworld";
const DAY: i64 = 24000;
/// 时间标记在一天里的刻数（`timeline/day.json`）。
const MARKERS: [(&str, i64); 4] = [("minecraft:day", 1000), ("minecraft:noon", 6000), ("minecraft:night", 13000), ("minecraft:midnight", 18000)];
/// 时间线和它的周期。
const TIMELINES: [(&str, i64); 3] = [("minecraft:day", DAY), ("minecraft:moon", 8 * DAY), ("minecraft:villager_schedule", DAY)];

pub fn node() -> Node {
    lit("time")
        .then(lit("set").then(arg("time", Ty::Time(0)).run(set)).then(arg("timemarker", Ty::Id).run(set_marker)))
        .then(lit("add").then(arg("time", Ty::Time(i32::MIN)).run(add)))
        .then(
            lit("query")
                .then(lit("time").run(query))
                .then(lit("gametime").run(game_time))
                .then(arg("timeline", Ty::Id).run(timeline).then(lit("repetition").run(timeline))),
        )
        .then(undone(lit("pause"), "time pause"))
        .then(undone(lit("resume"), "time resume"))
        .then(lit("rate").missing("time rate").then(arg("rate", Ty::Float(1e-5, 1000.0)).run(never)))
        .then(lit("of").missing("time of").then(arg("args", Ty::Rest).run(never)))
}

/// `wrapTime`
fn wrap(t: i64) -> i32 {
    (t % i32::MAX as i64) as i32
}

fn set(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = a.int("time")?;
    if c.host.clock() == t as i64 {
        return Err(err("commands.time.set.already_at_time", &[CLOCK, &t.to_string()]));
    }
    c.host.set_clock(t as i64);
    c.success(s, "commands.time.set.absolute", &[CLOCK, &t.to_string()]);
    Ok(t)
}

/// `moveToTimeMarker`：往后走到下一次。
fn set_marker(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = a.str("timemarker")?;
    let Some((_, at)) = MARKERS.iter().find(|m| m.0 == id) else { return Err(err("commands.time.no_time_marker_found", &[id, CLOCK])) };
    let now = c.host.clock();
    let left = (at - now).rem_euclid(DAY);
    if left == 0 {
        return Err(err("commands.time.set.already_at_time_marker", &[CLOCK, id]));
    }
    c.host.set_clock(now + left);
    c.success(s, "commands.time.set.time_marker", &[CLOCK, id]);
    Ok(wrap(now + left))
}

fn add(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = (c.host.clock() + a.int("time")? as i64).max(0);
    c.host.set_clock(t);
    c.success(s, "commands.time.set.absolute", &[CLOCK, &t.to_string()]);
    Ok(wrap(t))
}

fn query(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let t = c.host.clock();
    c.success(s, "commands.time.query.absolute", &[CLOCK, &t.to_string()]);
    Ok(wrap(t))
}

fn game_time(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let t = c.time() as i64;
    c.success(s, "commands.time.query.gametime", &[&t.to_string()]);
    Ok(wrap(t))
}

fn timeline(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = a.str("timeline")?;
    let Some((_, period)) = TIMELINES.iter().find(|t| t.0 == id) else {
        return Err(err("argument.resource.not_found", &[id, "minecraft:timeline"]));
    };
    let t = c.host.clock();
    let (key, v) = if a.has("repetition") {
        ("commands.time.query.timeline.repetitions", t.div_euclid(*period))
    } else {
        ("commands.time.query.timeline", t.rem_euclid(*period))
    };
    c.success(s, key, &[id, &v.to_string()]);
    Ok(wrap(v))
}
