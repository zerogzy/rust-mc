//! `bossbar`，照抄原版 26.3 `BossBarCommands`（openspec 变更 commands-display）。
//! 查询观众照 `net/minecraft/server/commands/BossBarCommands.java` 的 `getPlayers`，用全服在线名单匹配已分配的 UUID。

use super::Res;
use crate::commands::args::{Named, Ty};
use crate::commands::display::{BAR_COLORS, BAR_STYLES, BossBar};
use crate::commands::entities::split;
use crate::commands::exec::{Ctx, Run};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{component, err};
use crate::hooks::command::{PermissionLevel, Text};

pub fn node() -> Node {
    let id = || arg("id", Ty::Named(Named::BossBar));
    let number = |k: &'static str, name: &'static str, min: i32, f: Run| lit(k).then(arg(name, Ty::Int(min, i32::MAX)).run(f));
    let set = id()
        .then(lit("name").then(arg("name", Ty::Component).run(set_name)))
        .then(lit("color").then_all(BAR_COLORS.map(|c| lit(c.0).run(set_color))))
        .then(lit("style").then_all(BAR_STYLES.map(|s| lit(s).run(set_style))))
        .then(number("value", "value", 0, set_value))
        .then(number("max", "max", 1, set_max))
        .then(lit("visible").then(arg("visible", Ty::Bool).run(set_visible)))
        .then(lit("players").run(set_players).then(arg("targets", Ty::PLAYERS).run(set_players)));
    let get = id()
        .then(lit("value").run(get_value))
        .then(lit("max").run(get_max))
        .then(lit("visible").run(get_visible))
        .then(lit("players").run(get_players));
    lit("bossbar")
        .level(PermissionLevel::Gamemasters)
        .then(lit("add").then(arg("id", Ty::Id).then(arg("name", Ty::Component).run(add))))
        .then(lit("remove").then(id().run(remove)))
        .then(lit("list").run(list))
        .then(lit("set").then(set))
        .then(lit("get").then(get))
}

/// 第几条（`getBossBar`）。
pub(super) fn find(c: &Ctx, a: &Args) -> Res<usize> {
    let id = a.str("id")?;
    c.cmds.display.bars.iter().position(|b| b.id == id).ok_or_else(|| err("commands.bossbar.unknown", &[id]))
}

fn bar<'a>(c: &'a Ctx, a: &Args) -> Res<&'a BossBar> {
    find(c, a).map(|i| &c.cmds.display.bars[i])
}

/// 改一项，和原来一样时报 `same`；返回改完以后的名字。
fn change<T: PartialEq>(c: &mut Ctx, a: &Args, new: T, same: &'static str, field: impl FnOnce(&mut BossBar) -> &mut T) -> Res<Text> {
    let i = find(c, a)?;
    let b = &mut c.cmds.display.bars[i];
    let old = field(b);
    if *old == new {
        return Err(err(same, &[]));
    }
    *old = new;
    Ok(b.shown())
}

fn add(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = a.str("id")?;
    if c.cmds.display.bars.iter().any(|b| b.id == id) {
        return Err(err("commands.bossbar.create.failed", &[id]));
    }
    let b = BossBar::new(id, component::resolve(c, s, a.tag("name")?)?);
    let shown = b.shown();
    c.cmds.display.bars.push(b);
    c.success_with(s, "commands.bossbar.create.success", vec![shown]);
    Ok(c.cmds.display.bars.len() as i32)
}

fn remove(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let i = find(c, a)?;
    let b = c.cmds.display.bars.remove(i);
    c.success_with(s, "commands.bossbar.remove.success", vec![b.shown()]);
    Ok(c.cmds.display.bars.len() as i32)
}

fn list(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let names: Vec<Text> = c.cmds.display.bars.iter().map(BossBar::shown).collect();
    let n = names.len();
    if names.is_empty() {
        c.success(s, "commands.bossbar.list.bars.none", &[]);
    } else {
        c.success_with(s, "commands.bossbar.list.bars.some", texts![n, Text::list(names)]);
    }
    Ok(n as i32)
}

// ---------------- set ----------------

fn set_name(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    find(c, a)?;
    let name = component::resolve(c, s, a.tag("name")?)?;
    let shown = change(c, a, name, "commands.bossbar.set.name.unchanged", |b| &mut b.name)?;
    c.success_with(s, "commands.bossbar.set.name.success", vec![shown]);
    Ok(0)
}

/// 命令最后那个词是表里的第几个。
fn picked(a: &Args, mut names: impl Iterator<Item = &'static str>) -> usize {
    names.position(|n| a.lits.last() == Some(&n)).unwrap_or(0)
}

fn set_color(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let color = picked(a, BAR_COLORS.iter().map(|c| c.0));
    let shown = change(c, a, color, "commands.bossbar.set.color.unchanged", |b| &mut b.color)?;
    c.success_with(s, "commands.bossbar.set.color.success", vec![shown]);
    Ok(0)
}

fn set_style(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let style = picked(a, BAR_STYLES.into_iter());
    let shown = change(c, a, style, "commands.bossbar.set.style.unchanged", |b| &mut b.style)?;
    c.success_with(s, "commands.bossbar.set.style.success", vec![shown]);
    Ok(0)
}

fn set_value(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let v = a.int("value")?;
    let shown = change(c, a, v, "commands.bossbar.set.value.unchanged", |b| &mut b.value)?;
    c.success_with(s, "commands.bossbar.set.value.success", texts![shown, v]);
    Ok(v)
}

fn set_max(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let v = a.int("max")?;
    let shown = change(c, a, v, "commands.bossbar.set.max.unchanged", |b| &mut b.max)?;
    c.success_with(s, "commands.bossbar.set.max.success", texts![shown, v]);
    Ok(v)
}

fn set_visible(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let v = a.bool("visible")?;
    let [same, done] = if v {
        ["commands.bossbar.set.visibility.unchanged.visible", "commands.bossbar.set.visible.success.visible"]
    } else {
        ["commands.bossbar.set.visibility.unchanged.hidden", "commands.bossbar.set.visible.success.hidden"]
    };
    let shown = change(c, a, v, same, |b| &mut b.visible)?;
    c.success_with(s, done, vec![shown]);
    Ok(0)
}

/// 没写给谁看就是谁也不给（`setPlayers`，`getOptionalPlayers`）。
fn set_players(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    find(c, a)?;
    let who = match a.opt_target("targets") {
        Some(t) => t.find(c.cmds, c.host, s, true)?,
        None => Vec::new(),
    };
    // 排好再比：换了次序不算变
    let mut players: Vec<[i32; 4]> = who.iter().map(|e| c.cmds.uuid(c.host, *e)).collect();
    players.sort_unstable();
    let shown = change(c, a, players, "commands.bossbar.set.players.unchanged", |b| {
        b.players.sort_unstable();
        &mut b.players
    })?;
    let names = who.into_iter().map(|e| c.name(e)).collect();
    tell_players(c, s, ["commands.bossbar.set.players.success.some", "commands.bossbar.set.players.success.none"], shown, names)
}

/// 反馈有几个人看、各是谁；keys = 有人、没人的语言键。
fn tell_players(c: &mut Ctx, s: &Source, keys: [&'static str; 2], shown: Text, names: Vec<Text>) -> Res<i32> {
    let count = names.len();
    if count == 0 {
        c.success_with(s, keys[1], vec![shown]);
    } else {
        c.success_with(s, keys[0], texts![shown, count, Text::list(names)]);
    }
    Ok(count as i32)
}

// ---------------- get ----------------

fn get_value(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (shown, v) = bar(c, a).map(|b| (b.shown(), b.value))?;
    c.success_with(s, "commands.bossbar.get.value", texts![shown, v]);
    Ok(v)
}

fn get_max(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (shown, v) = bar(c, a).map(|b| (b.shown(), b.max))?;
    c.success_with(s, "commands.bossbar.get.max", texts![shown, v]);
    Ok(v)
}

fn get_visible(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (shown, v) = bar(c, a).map(|b| (b.shown(), b.visible))?;
    c.success_with(s, if v { "commands.bossbar.get.visible.visible" } else { "commands.bossbar.get.visible.hidden" }, vec![shown]);
    Ok(v as i32)
}

/// 只数在线的（`getPlayers`）。
fn get_players(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let bar = bar(c, a)?;
    let shown = bar.shown();
    let names = c.host.players().into_iter()
        .filter(|(id, _)| bar.players.contains(&split(*id)))
        .map(|(_, name)| match c.cmds.scoreboard.team_of(&name) {
            Some((_, team)) => team.format(Text::from(name)),
            None => Text::from(name),
        })
        .collect();
    tell_players(c, s, ["commands.bossbar.get.players.some", "commands.bossbar.get.players.none"], shown, names)
}
