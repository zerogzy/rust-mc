//! `stopwatch`、`waypoint`、`posteffect`，照抄原版 26.3 `StopwatchCommand`、`WaypointCommand`、`PostEffectCommand`
//! （openspec 变更 commands-display）。

use super::Res;
use crate::commands::args::{Named, Ty};
use crate::commands::component::COLORS;
use crate::commands::display::{DEFAULT_STYLE, ICON, Stopwatch};
use crate::commands::entity::EntityId;
use crate::commands::err;
use crate::commands::exec::{Ctx, Run, Tally, Who};
use crate::commands::nbt::{Compound, Tag};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::hooks::command::PermissionLevel;

pub fn nodes() -> [Node; 3] {
    [stopwatch(), waypoint(), post_effect()].map(|n| n.level(PermissionLevel::Gamemasters))
}

// ---------------- stopwatch ----------------

fn stopwatch() -> Node {
    let id = || arg("id", Ty::Named(Named::Stopwatch));
    lit("stopwatch")
        .then(lit("create").then(arg("id", Ty::Id).run(create)))
        .then(lit("query").then(id().run(query).then(arg("scale", Ty::Double).run(query))))
        .then(lit("restart").then(id().run(restart)))
        .then(lit("remove").then(id().run(remove)))
}

/// 这块秒表走了几秒。
pub(super) fn seconds(c: &Ctx, a: &Args) -> Res<f64> {
    let id = a.str("id")?;
    c.cmds.display.watches.get(id).map(Stopwatch::seconds).ok_or_else(|| lost(id))
}

fn lost(id: &str) -> crate::hooks::command::CommandError {
    err("commands.stopwatch.does_not_exist", &[id])
}

fn create(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = a.str("id")?;
    if c.cmds.display.watches.contains_key(id) {
        return Err(err("commands.stopwatch.already_exists", &[id]));
    }
    c.cmds.display.watches.insert(id.into(), Stopwatch::new(0));
    c.success(s, "commands.stopwatch.create.success", &[id]);
    Ok(1)
}

fn query(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let v = seconds(c, a)?;
    c.success(s, "commands.stopwatch.query", &[a.str("id")?, &format!("{v:?}")]);
    Ok((v * a.opt_num("scale").unwrap_or(1.0)) as i32)
}

fn restart(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = a.str("id")?;
    *c.cmds.display.watches.get_mut(id).ok_or_else(|| lost(id))? = Stopwatch::new(0);
    c.success(s, "commands.stopwatch.restart.success", &[id]);
    Ok(1)
}

fn remove(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = a.str("id")?;
    c.cmds.display.watches.remove(id).ok_or_else(|| lost(id))?;
    c.success(s, "commands.stopwatch.remove.success", &[id]);
    Ok(1)
}

// ---------------- waypoint ----------------

fn waypoint() -> Node {
    let color = lit("color")
        .then(arg("color", Ty::TeamColor).run(set_color))
        .then(lit("hex").then(arg("color", Ty::HexColor).run(set_color)))
        .then(lit("reset").run(reset_color));
    let style = lit("style").then(lit("reset").run(set_style)).then(lit("set").then(arg("style", Ty::Id).run(set_style)));
    lit("waypoint").then(lit("list").run(list)).then(lit("modify").then(arg("waypoint", Ty::ENTITY).then(color).then(style)))
}

fn list(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    const DIMENSION: &str = "minecraft:overworld";
    let all = c.cmds.transmitters(c.host.player(), c.host.slot(crate::commands::ARMOR_SLOT), c.host.mobs());
    if all.is_empty() {
        c.success(s, "commands.waypoint.list.empty", &[DIMENSION]);
        return Ok(0);
    }
    let names: Vec<String> = all.iter().map(|e| c.name(*e)).collect();
    c.success(s, "commands.waypoint.list.success", &[&names.len().to_string(), DIMENSION, &names.join(", ")]);
    Ok(names.len() as i32)
}

/// 改这个活物的图标（`mutateIcon`）；改回默认的样子就不留这个键。
fn edit(c: &mut Ctx, s: &Source, a: &Args, f: impl FnOnce(&mut Compound)) -> Res<()> {
    let id = c.entity(s, a.target("waypoint")?)?;
    if !matches!(id, EntityId::Player | EntityId::Mob(_)) {
        return Err(err("argument.waypoint.invalid", &[]));
    }
    let extra = c.cmds.extra.entry(id).or_default();
    let mut icon = extra.remove(ICON).and_then(|t| t.as_compound().cloned()).unwrap_or_default();
    icon.entry("style".into()).or_insert_with(|| Tag::String(DEFAULT_STYLE.into()));
    f(&mut icon);
    if icon.contains_key("color") || icon.get("style").and_then(Tag::as_str) != Some(DEFAULT_STYLE) {
        extra.insert(ICON.into(), Tag::Compound(icon));
    } else if extra.is_empty() {
        c.cmds.extra.remove(&id);
    }
    Ok(())
}

fn set_color(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    // 两种写法的参数都叫 color：hex 的读出来是数，带不透明度（`ARGB.color`）；有名字的是字
    let (color, shown) = match a.opt_int("color") {
        Some(v) => (v as u32 | 0xFF00_0000, format!("{:06X}", v & 0xFF_FFFF)),
        None => {
            let name = a.str("color")?;
            (COLORS.iter().find(|c| c.0 == name).map_or(0, |c| c.1), name.to_string())
        }
    };
    edit(c, s, a, |icon| {
        icon.insert("color".into(), Tag::Int(color as i32));
    })?;
    c.success(s, "commands.waypoint.modify.color", &[&shown]);
    Ok(0)
}

fn reset_color(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    edit(c, s, a, |icon| {
        icon.remove("color");
    })?;
    c.success(s, "commands.waypoint.modify.color.reset", &[]);
    Ok(0)
}

fn set_style(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let style = a.opt_str("style").unwrap_or(DEFAULT_STYLE).to_string();
    edit(c, s, a, |icon| {
        icon.insert("style".into(), Tag::String(style));
    })?;
    c.success(s, "commands.waypoint.modify.style", &[]);
    Ok(0)
}

// ---------------- posteffect ----------------

fn post_effect() -> Node {
    let one = |k: &'static str, f: Run| lit(k).then(arg("targets", Ty::PLAYERS).then(arg("posteffect", Ty::Named(Named::PostEffect)).run(f)));
    lit("posteffect")
        .then(one("add", add_effect))
        .then(lit("clear").then(arg("targets", Ty::PLAYERS).run(clear_effects)))
        .then(lit("list").then(arg("target", Ty::PLAYER).run(list_effects)))
        .then(one("remove", remove_effect))
}

/// 改好了反馈，没改成报 `failed`（`CommandResponseTracker`）。
fn respond(c: &mut Ctx, s: &Source, done: bool, failed: &'static str, keys: [&'static str; 2], id: Option<&str>) -> Res<i32> {
    let mut t = Tally::default();
    t.add(Who::Entity(EntityId::Player), done as i32);
    t.send(c, s, Some(failed), keys, |who, _| id.map(str::to_string).into_iter().chain([who.to_string()]).collect())
}

fn add_effect(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("targets")?)?;
    let id = a.str("posteffect")?;
    let new = !c.cmds.display.effects.iter().any(|e| e == id);
    if new {
        c.cmds.display.effects.push(id.into());
    }
    let keys = ["commands.posteffect.add.success.single", "commands.posteffect.add.success.multiple"];
    respond(c, s, new, "commands.posteffect.add.failed", keys, Some(id))
}

fn clear_effects(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("targets")?)?;
    let some = !std::mem::take(&mut c.cmds.display.effects).is_empty();
    let keys = ["commands.posteffect.clear.success.single", "commands.posteffect.clear.success.multiple"];
    respond(c, s, some, "commands.posteffect.clear.failed", keys, None)
}

fn remove_effect(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("targets")?)?;
    let id = a.str("posteffect")?;
    let before = c.cmds.display.effects.len();
    c.cmds.display.effects.retain(|e| e != id);
    let gone = c.cmds.display.effects.len() < before;
    let keys = ["commands.posteffect.remove.success.single", "commands.posteffect.remove.success.multiple"];
    respond(c, s, gone, "commands.posteffect.remove.failed", keys, Some(id))
}

fn list_effects(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("target")?)?;
    let (me, all) = (c.name(EntityId::Player), c.cmds.display.effects.clone());
    if all.is_empty() {
        c.success(s, "commands.posteffect.list.empty", &[&me]);
    } else {
        c.success(s, "commands.posteffect.list.success", &[&me, &all.len().to_string(), &all.join(", ")]);
    }
    Ok(all.len() as i32)
}
