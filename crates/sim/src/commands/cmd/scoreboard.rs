//! `scoreboard`，照抄原版 26.3 `ScoreboardCommand`、`OperationArgument`。显示位置只有侧边栏画得出来。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::exec::{Ctx, Run, Tally, Who};
use crate::commands::scoreboard::{NumberFormat, Objective};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{component, err};

pub fn node() -> Node {
    let objective = |f: Run| arg("objective", Ty::Objective).run(f);
    let targets = || arg("targets", Ty::Holder { multiple: true });
    let score = |k: &'static str, min| lit(k).then(targets().then(arg("objective", Ty::Objective).then(arg("score", Ty::Int(min, i32::MAX)).run(change))));
    // addNumberFormats：什么都不写是清掉
    let formats = |n: Node, f: Run| {
        let style = lit("styled").then(arg("style", Ty::Style).run(f));
        n.run(f).then(lit("blank").run(f)).then(lit("fixed").then(arg("contents", Ty::Component).run(f))).then(style)
    };
    let objectives = lit("objectives")
        .then(lit("list").run(list_objectives))
        .then(lit("add").then(arg("objective", Ty::Word).then(arg("criteria", Ty::Criteria).run(add_objective).then(arg("displayName", Ty::Component).run(add_objective)))))
        .then(lit("modify").then(
            arg("objective", Ty::Objective)
                .then(lit("displayname").then(arg("displayName", Ty::Component).run(display_name)))
                .then(lit("rendertype").then(lit("integer").run(render_type)).then(lit("hearts").run(render_type)))
                .then(lit("displayautoupdate").then(arg("value", Ty::Bool).run(auto_update)))
                .then(formats(lit("numberformat"), objective_format)),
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
                .then(lit("name").then(targets().then(objective(score_name).then(arg("name", Ty::Component).run(score_name)))))
                .then(lit("numberformat").then(targets().then(formats(arg("objective", Ty::Objective), score_format)))),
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

/// `ObjectiveArgument.getWritableObjective`：自己会变的那几种准则改不了。
fn writable(c: &Ctx, a: &Args, name: &str) -> Res<String> {
    let o = objective(c, a, name)?;
    if c.cmds.scoreboard.objective(&o).is_some_and(Objective::read_only) {
        return Err(err("arguments.objective.readonly", &[&o]));
    }
    Ok(o)
}

/// `getFormattedDisplayName`
pub fn shown(c: &Ctx, name: &str) -> String {
    c.cmds.scoreboard.objective(name).map_or_else(|| format!("[{name}]"), |o| format!("[{}]", o.display))
}

/// 名字在反馈里的样子（`getFeedbackDisplayName`）。
fn holder_name(c: &Ctx, name: &str) -> String {
    crate::commands::entity_nbt::holder_name(c.cmds, c.host, name)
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
        Some(t) => component::resolve_line(c, s, t)?,
        None => name.to_string().into(),
    };
    let render = if criteria == "health" { "hearts" } else { "integer" };
    let o = Objective { criteria: criteria.to_string(), display, auto_update: false, render: render.into(), format: None };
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
    let display = component::resolve_line(c, s, a.tag("displayName")?)?;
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

/// 命令里写的数字格式；没写是 None。
fn number_format(c: &mut Ctx, s: &Source, a: &Args) -> Res<Option<NumberFormat>> {
    Ok(if a.has("blank") {
        Some(NumberFormat::Blank)
    } else if a.has("fixed") {
        Some(NumberFormat::Fixed(component::resolve_line(c, s, a.tag("contents")?)?))
    } else if a.has("styled") {
        let color = a.compound("style")?.get("color").and_then(|t| t.as_str()).and_then(component::color);
        Some(NumberFormat::Styled(color))
    } else {
        None
    })
}

fn objective_format(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let name = objective(c, a, "objective")?;
    let format = number_format(c, s, a)?;
    let key = if format.is_some() { "commands.scoreboard.objectives.modify.objectiveFormat.set" } else { "commands.scoreboard.objectives.modify.objectiveFormat.clear" };
    if let Some(o) = c.cmds.scoreboard.objective_mut(&name) {
        o.format = format;
    }
    c.success(s, key, &[&name]);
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
    let display = c.cmds.scoreboard.objective(&name).map_or(String::new(), |o| o.display.to_string());
    c.success(s, "commands.scoreboard.objectives.display.set", &[slot, &display]);
    Ok(0)
}

// ---------------- 分数 ----------------

fn list_holders(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    // getTrackedPlayers：列的是记分板里的名字，实体就是它的 UUID
    let names: Vec<String> = c.cmds.scoreboard.holders().cloned().collect();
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
    let o = writable(c, a, "objective")?;
    let v = a.int("score")?;
    let display = shown(c, &o);
    let mut tally = Tally::default();
    for n in names {
        let old = c.cmds.scoreboard.get_or_create(&n, &o);
        let new = if a.has("set") {
            v
        } else if a.has("add") {
            old.wrapping_add(v)
        } else {
            old.wrapping_sub(v)
        };
        c.cmds.set_score(c.host, &n, &o, new);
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

/// `players display name`：不写名字是清掉。
fn score_name(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let names = c.holders(s, a.holder("targets")?, true)?;
    let o = objective(c, a, "objective")?;
    let name = match a.opt_tag("name") {
        Some(t) => Some(component::resolve_line(c, s, t)?),
        None => None,
    };
    let display = shown(c, &o);
    let mut tally = Tally::default();
    for n in names {
        c.cmds.scoreboard.set_display(&n, &o, name.clone());
        tally.add(Who::Name(n), 1);
    }
    match name {
        None => {
            let keys = ["commands.scoreboard.players.display.name.clear.success.single", "commands.scoreboard.players.display.name.clear.success.multiple"];
            tally.send(c, s, None, keys, |who, _| vec![who.to_string(), display.clone()])
        }
        Some(name) => {
            let keys = ["commands.scoreboard.players.display.name.set.success.single", "commands.scoreboard.players.display.name.set.success.multiple"];
            tally.send(c, s, None, keys, |who, _| vec![name.to_string(), who.to_string(), display.clone()])
        }
    }
}

/// `players display numberformat`
fn score_format(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let names = c.holders(s, a.holder("targets")?, true)?;
    let o = objective(c, a, "objective")?;
    let format = number_format(c, s, a)?;
    let display = shown(c, &o);
    let mut tally = Tally::default();
    for n in names {
        c.cmds.scoreboard.set_format(&n, &o, format.clone());
        tally.add(Who::Name(n), 1);
    }
    let keys = if format.is_none() {
        ["commands.scoreboard.players.display.numberFormat.clear.success.single", "commands.scoreboard.players.display.numberFormat.clear.success.multiple"]
    } else {
        ["commands.scoreboard.players.display.numberFormat.set.success.single", "commands.scoreboard.players.display.numberFormat.set.success.multiple"]
    };
    tally.send(c, s, None, keys, |who, _| vec![who.to_string(), display.clone()])
}

fn operation(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let targets = c.holders(s, a.holder("targets")?, true)?;
    let to = writable(c, a, "targetObjective")?;
    let op = a.str("operation")?;
    let sources = c.holders(s, a.holder("source")?, true)?;
    let from = objective(c, a, "sourceObjective")?;
    let display = shown(c, &to);
    let mut tally = Tally::default();
    for t in targets {
        c.cmds.scoreboard.get_or_create(&t, &to);
        for f in &sources {
            let board = &mut c.cmds.scoreboard;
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
                    c.cmds.set_score(c.host, f, &from, x);
                    y
                }
            };
            c.cmds.set_score(c.host, &t, &to, new);
        }
        let v = c.cmds.scoreboard.get_or_create(&t, &to);
        tally.add(Who::Name(t), v);
    }
    let keys = ["commands.scoreboard.players.operation.success.single", "commands.scoreboard.players.operation.success.multiple"];
    Ok(tally.send_any(c, s, keys, |who, total| vec![display.clone(), who.to_string(), total.to_string()]))
}
