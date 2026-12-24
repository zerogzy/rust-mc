//! `function`、`return`、`schedule`、`reload`，照抄原版 26.3 `FunctionCommand`、`ReturnCommand`、`ScheduleCommand`、`ReloadCommand`、
//! `world/level/timers/TimerQueue`。

use super::{Res, data};
use crate::commands::args::Ty;
use crate::commands::exec::{Ctx, Exec, Modifier};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, To, arg, lit};
use crate::commands::{Scheduled, err};

pub fn nodes() -> Vec<Node> {
    let time = |n: &'static str| lit(n).run(schedule);
    vec![
        lit("function").then(
            arg("name", Ty::Function)
                .exec(Exec::Function)
                .then(arg("arguments", Ty::Compound).exec(Exec::Function))
                .then(lit("with").then_all(data::providers("source", &|| vec![arg("path", Ty::Path).exec(Exec::Function)], Some(Exec::Function)))),
        ),
        lit("return")
            .then(arg("value", Ty::INT).exec(Exec::Return))
            .then(lit("fail").exec(Exec::ReturnFail))
            .then(lit("run").modifier(To::Root, Modifier::ReturnRun, false)),
        lit("schedule")
            .then(lit("function").then(arg("function", Ty::Function).then(arg("time", Ty::Time(0)).run(schedule).then(time("append")).then(time("replace")))))
            .then(lit("clear").then(arg("id", Ty::Id).run(clear))),
        lit("reload").run(reload),
    ]
}

fn schedule(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (tag, id) = a.function("function")?;
    let found = c.cmds.lib.find(tag, id)?;
    let time = a.int("time")?;
    if time == 0 {
        return Err(err("commands.schedule.same_tick", &[]));
    }
    if !tag && found.iter().any(|f| f.is_macro()) {
        return Err(err("commands.schedule.macro", &[]));
    }
    let at = c.time() + time as u64;
    let name = if tag { format!("#{id}") } else { id.to_string() };
    let queue = &mut c.cmds.schedule;
    if !a.has("append") {
        queue.retain(|e| e.id != name);
    }
    // TimerQueue.schedule：同一刻已经排着同一个就不再排
    let e = Scheduled { at, id: name };
    if !queue.contains(&e) {
        queue.insert(queue.partition_point(|x| x.at <= at), e);
    }
    let key = if tag { "commands.schedule.created.tag" } else { "commands.schedule.created.function" };
    c.success(s, key, &[id, &time.to_string(), &at.to_string()]);
    Ok((at % i32::MAX as u64) as i32)
}

fn clear(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = a.str("id")?;
    let before = c.cmds.schedule.len();
    c.cmds.schedule.retain(|e| e.id != id);
    let n = before - c.cmds.schedule.len();
    if n == 0 {
        return Err(err("commands.schedule.cleared.failure", &[id]));
    }
    c.success(s, "commands.schedule.cleared.success", &[&n.to_string(), id]);
    Ok(n as i32)
}

fn reload(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    c.success(s, "commands.reload.success", &[]);
    let hooks = c.host.level().hooks.clone();
    c.cmds.reload(&hooks);
    Ok(0)
}
