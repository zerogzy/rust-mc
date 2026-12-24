//! `scoreboard`，照抄原版 26.3 `ScoreboardCommand`、`OperationArgument`。显示位置、数字格式只记住或忽略，列为缺。

use super::{Res, never};
use crate::commands::args::Ty;
use crate::commands::exec::{Ctx, Run, Tally, Who};
use crate::commands::scoreboard::Objective;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{component, err};

pub fn node() -> Node {
    let objective = |f: Run| arg("objective", Ty::Objective).run(f);
    let targets = || arg("targets", Ty::Holder { multiple: true });
    let score = |k: &'static str, min| lit(k).then(targets().then(arg("objective", Ty::Objective).then(arg("score", Ty::Int(min, i32::MAX)).run(change))));
    // 数字格式：没有地方显示，执行到时报错
    let formats = |n: Node| {
        let style = lit("styled").then(arg("style", Ty::Tag).run(never));
        n.run(never).then(lit("blank").run(never)).then(lit("fixed").then(arg("contents", Ty::Component).run(never))).then(style)
    };
    let objectives = lit("objectives")
        .then(lit("list").run(list_objectives))
        .then(lit("add").then(arg("objective", Ty::Word).then(arg("criteria", Ty::Criteria).run(add_objective).then(arg("displayName", Ty::Component).run(add_objective)))))
        .then(lit("modify").then(
            arg("objective", Ty::Objective)
                .then(lit("displayname").then(arg("displayName", Ty::Component).run(display_name)))
                .then(lit("rendertype").then(lit("integer").run(render_type)).then(lit("hearts").run(render_type)))
                .then(lit("displayautoupdate").then(arg("value", Ty::Bool).run(auto_update)))
                .then(formats(lit("numberformat").missing("分数的数字格式"))),
        ))
        .then(lit("remove").then(objective(remove_objective)))
        .then(lit("setdisplay").then(arg("slot", Ty::DisplaySlot).run(set_display).then(objective(set_display))));
    let players = lit("players")
        .then(lit("list").run(list_holders).then(arg("target", Ty::Holder { multiple: false }).run(list_scores)))
        .then(lit("get").then(arg("target", Ty::Holder { multiple: false }).then(objective(get))))
        .then(score("set", i32::MIN))
        .then(score("add", 0))
        .then(score("remove", 0))
        .then(lit("reset").then(targets().run(reset).then(objective(reset))))
        .then(lit("enable").then(targets().then(objective(enable))))
        .then(
            lit("display")
                .missing("分数的显示")
                .then(lit("name").then(targets().then(objective(never).then(arg("name", Ty::Component).run(never)))))
                .then(lit("numberformat").then(targets().then(formats(arg("objective", Ty::Objective))))),
        )
        .then(lit("operation").then(targets().then(arg("targetObjective", Ty::Objective).then(
            arg("operation", Ty::Operation).then(arg("source", Ty::Holder { multiple: true }).then(arg("sourceObjective", Ty::Objective).run(operation))),
        ))));
    lit("scoreboard").then(objectives).then(players)
}

/// `ObjectiveArgument.getObjective`：参数里写的记分项，没有时报错。
pub fn objective(c: &Ctx, a: &Args, name: &str) -> Res<String> {
    let o = a.str(name)?;
    if c.cmds.scoreboard.objective(o).is_none() {
        return Err(err("arguments.objective.notFound", &[o]));
    }
    Ok(o.to_string())
}

/// `getFormattedDisplayName`
fn shown(c: &Ctx, name: &str) -> String {
    format!("[{}]", c.cmds.scoreboard.objective(name).map_or(name, |o| &o.display))
}

/// 名字在反馈里的样子（`getFeedbackDisplayName`）。
fn holder_name(c: &Ctx, name: &str) -> String {
    match crate::commands::entity::parse_mob_uuid(name) {
        Some(id) => c.name(crate::commands::EntityId::Mob(id)),
        None => name.to_string(),
    }
}

// ---------------- 记分项 ----------------

fn list_objectives(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let names: Vec<String> = c.cmds.scoreboard.objectives().map(|o| format!("[{}]", o.1.display)).collect();
    if names.is_empty() {
        c.success(s, "commands.scoreboard.objectives.list.empty", &[]);
    } else {
        c.success(s, "commands.scoreboard.objectives.list.success", &[&names.len().to_string(), &names.join(", ")]);
    }
    Ok(names.len() as i32)
}

fn add_objective(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (name, criteria) = (a.str("objective")?, a.str("criteria")?);
    let display = match a.opt_tag("displayName") {
        Some(t) => component::resolve(c, s, t)?.0,
        None => name.to_string(),
    };
    let render = if criteria == "health" { "hearts" } else { "integer" };
    let o = Objective { criteria: criteria.to_string(), display, auto_update: false, render: render.into() };
    if !c.cmds.scoreboard.add_objective(name, o) {
        return Err(err("commands.scoreboard.objectives.add.duplicate", &[]));
    }
    c.success(s, "commands.scoreboard.objectives.add.success", &[&shown(c, name)]);
    Ok(c.cmds.scoreboard.objectives().count() as i32)
}

fn remove_objective(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let name = objective(c, a, "objective")?;
    let display = shown(c, &name);
    c.cmds.scoreboard.remove_objective(&name);
    c.success(s, "commands.scoreboard.objectives.remove.success", &[&display]);
    Ok(c.cmds.scoreboard.objectives().count() as i32)
}

fn display_name(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let name = objective(c, a, "objective")?;
    let display = component::resolve(c, s, a.tag("displayName")?)?.0;
    let Some(o) = c.cmds.scoreboard.objective_mut(&name) else { return Ok(0) };
    if o.display != display {
        o.display = display;
        c.success(s, "commands.scoreboard.objectives.modify.displayname", &[&name, &shown(c, &name)]);
    }
    Ok(0)
}

fn render_type(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let name = objective(c, a, "objective")?;
    let kind = if a.has("hearts") { "hearts" } else { "integer" };
    let Some(o) = c.cmds.scoreboard.objective_mut(&name) else { return Ok(0) };
    if o.render != kind {
        o.render = kind.into();
        c.success(s, "commands.scoreboard.objectives.modify.rendertype", &[&shown(c, &name)]);
    }
    Ok(0)
}

fn auto_update(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let name = objective(c, a, "objective")?;
    let on = a.bool("value")?;
    let Some(o) = c.cmds.scoreboard.objective_mut(&name) else { return Ok(0) };
    if o.auto_update != on {
        o.auto_update = on;
        let key = if on { "commands.scoreboard.objectives.modify.displayAutoUpdate.enable" } else { "commands.scoreboard.objectives.modify.displayAutoUpdate.disable" };
        c.success(s, key, &[&name, &shown(c, &name)]);
    }
    Ok(0)
}

fn set_display(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let slot = a.str("slot")?;
    if a.get("objective").is_none() {
        if c.cmds.scoreboard.slots.remove(slot).is_none() {
            return Err(err("commands.scoreboard.objectives.display.alreadyEmpty", &[]));
        }
        c.success(s, "commands.scoreboard.objectives.display.cleared", &[slot]);
        return Ok(0);
    }
    let name = objective(c, a, "objective")?;
    if c.cmds.scoreboard.slots.get(slot) == Some(&name) {
        return Err(err("commands.scoreboard.objectives.display.alreadySet", &[]));
    }
    c.cmds.scoreboard.slots.insert(slot.to_string(), name.clone());
    let display = c.cmds.scoreboard.objective(&name).map_or(String::new(), |o| o.display.clone());
    c.success(s, "commands.scoreboard.objectives.display.set", &[slot, &display]);
    Ok(0)
}

// ---------------- 分数 ----------------

fn list_holders(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let names: Vec<String> = c.cmds.scoreboard.holders().map(|n| holder_name(c, n)).collect();
    if names.is_empty() {
        c.success(s, "commands.scoreboard.players.list.empty", &[]);
    } else {
        c.success(s, "commands.scoreboard.players.list.success", &[&names.len().to_string(), &names.join(", ")]);
    }
    Ok(names.len() as i32)
}

fn list_scores(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let holder = c.holder(s, a.holder("target")?)?;
    let who = holder_name(c, &holder);
    let list: Vec<(String, i32)> = c.cmds.scoreboard.scores_of(&holder).into_iter().map(|(o, v)| (shown(c, o), v)).collect();
    if list.is_empty() {
        c.success(s, "commands.scoreboard.players.list.entity.empty", &[&who]);
    } else {
        c.success(s, "commands.scoreboard.players.list.entity.success", &[&who, &list.len().to_string()]);
        for (o, v) in &list {
            c.success(s, "commands.scoreboard.players.list.entity.entry", &[o, &v.to_string()]);
        }
    }
    Ok(list.len() as i32)
}

fn get(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let holder = c.holder(s, a.holder("target")?)?;
    let o = objective(c, a, "objective")?;
    let who = holder_name(c, &holder);
    let v = c.cmds.scoreboard.get(&holder, &o).ok_or_else(|| err("commands.scoreboard.players.get.null", &[&o, &who]))?;
    c.success(s, "commands.scoreboard.players.get.success", &[&who, &v.to_string(), &shown(c, &o)]);
    Ok(v)
}

/// `setScore`、`addScore`、`removeScore`
fn change(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let names = c.holders(s, a.holder("targets")?, true)?;
    let o = objective(c, a, "objective")?;
    let v = a.int("score")?;
    let display = shown(c, &o);
    let mut tally = Tally::default();
    let board = &mut c.cmds.scoreboard;
    for n in names {
        let old = board.get_or_create(&n, &o);
        let new = if a.has("set") {
            v
        } else if a.has("add") {
            old.wrapping_add(v)
        } else {
            old.wrapping_sub(v)
        };
        board.set(&n, &o, new);
        tally.add(Who::Name(n), new);
    }
    let v = v.to_string();
    if a.has("set") {
        let keys = ["commands.scoreboard.players.set.success.single", "commands.scoreboard.players.set.success.multiple"];
        return tally.send(c, s, None, keys, |who, _| vec![display.clone(), who.to_string(), v.clone()]);
    }
    let keys = if a.has("add") {
        ["commands.scoreboard.players.add.success.single", "commands.scoreboard.players.add.success.multiple"]
    } else {
        ["commands.scoreboard.players.remove.success.single", "commands.scoreboard.players.remove.success.multiple"]
    };
    Ok(tally.send_any(c, s, keys, |who, total| vec![v.clone(), display.clone(), who.to_string(), total.to_string()]))
}

fn reset(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let names = c.holders(s, a.holder("targets")?, true)?;
    let o = if a.get("objective").is_some() { Some(objective(c, a, "objective")?) } else { None };
    let mut tally = Tally::default();
    for n in names {
        c.cmds.scoreboard.reset(&n, o.as_deref());
        tally.add(Who::Name(n), 1);
    }
    match o {
        None => {
            let keys = ["commands.scoreboard.players.reset.all.single", "commands.scoreboard.players.reset.all.multiple"];
            tally.send(c, s, None, keys, |who, _| vec![who.to_string()])
        }
        Some(o) => {
            let display = shown(c, &o);
            let keys = ["commands.scoreboard.players.reset.specific.single", "commands.scoreboard.players.reset.specific.multiple"];
            tally.send(c, s, None, keys, |who, _| vec![display.clone(), who.to_string()])
        }
    }
}

fn enable(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let names = c.holders(s, a.holder("targets")?, true)?;
    let o = objective(c, a, "objective")?;
    if c.cmds.scoreboard.objective(&o).is_none_or(|o| o.criteria != "trigger") {
        return Err(err("commands.scoreboard.players.enable.invalid", &[]));
    }
    let display = shown(c, &o);
    let mut tally = Tally::default();
    for n in names {
        if c.cmds.scoreboard.unlock(&n, &o) {
            tally.add(Who::Name(n), 1);
        }
    }
    let keys = ["commands.scoreboard.players.enable.success.single", "commands.scoreboard.players.enable.success.multiple"];
    tally.send(c, s, Some("commands.scoreboard.players.enable.failed"), keys, |who, _| vec![display.clone(), who.to_string()])
}

fn operation(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let targets = c.holders(s, a.holder("targets")?, true)?;
    let to = objective(c, a, "targetObjective")?;
    let op = a.str("operation")?;
    let sources = c.holders(s, a.holder("source")?, true)?;
    let from = objective(c, a, "sourceObjective")?;
    let display = shown(c, &to);
    let mut tally = Tally::default();
    let board = &mut c.cmds.scoreboard;
    for t in targets {
        board.get_or_create(&t, &to);
        for f in &sources {
            let (y, x) = (board.get_or_create(f, &from), board.get_or_create(&t, &to));
            let zero = || err("arguments.operation.div0", &[]);
            let new = match op {
                "=" => y,
                "+=" => x.wrapping_add(y),
                "-=" => x.wrapping_sub(y),
                "*=" => x.wrapping_mul(y),
                // Math.floorDiv、Math.floorMod
                "/=" if y == 0 => return Err(zero()),
                "/=" => (x as i64).div_euclid(y as i64) as i32 - (y < 0 && x as i64 % y as i64 != 0) as i32,
                "%=" if y == 0 => return Err(zero()),
                "%=" => {
                    let m = x as i64 % y as i64;
                    (if m != 0 && (m < 0) != (y < 0) { m + y as i64 } else { m }) as i32
                }
                "<" => x.min(y),
                ">" => x.max(y),
                _ => {
                    board.set(f, &from, x);
                    y
                }
            };
            board.set(&t, &to, new);
        }
        let v = board.get_or_create(&t, &to);
        tally.add(Who::Name(t), v);
    }
    let keys = ["commands.scoreboard.players.operation.success.single", "commands.scoreboard.players.operation.success.multiple"];
    Ok(tally.send_any(c, s, keys, |who, total| vec![display.clone(), who.to_string(), total.to_string()]))
}
