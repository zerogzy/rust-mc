//! `team`、`teammsg`（`tm`）、`trigger`，照抄原版 26.3 `TeamCommand`、`TeamMsgCommand`、`TriggerCommand`。

use super::Res;
use super::scoreboard::{objective, shown};
use crate::commands::args::Ty;
use crate::commands::entity::EntityId;
use crate::commands::exec::{Ctx, Run, Tally, Who};
use crate::commands::source::Source;
use crate::commands::team::{Team, Visibility};
use crate::commands::tree::{Args, Node, To, arg, lit};
use crate::commands::{component, err};
use crate::hooks::command::PermissionLevel;
use crate::mob::teams::CollisionRule;

pub fn nodes() -> Vec<Node> {
    let team = || arg("team", Ty::Team);
    let members = |f: Run| arg("members", Ty::Holder { multiple: true }).run(f);
    let flag = |k: &'static str, f: Run| lit(k).then(arg("allowed", Ty::Bool).run(f));
    let one_of = |k: &'static str, f: Run, names: [&'static str; 4]| lit(k).then_all(names.map(|n| lit(n).run(f)));
    let sight = ["never", "hideForOtherTeams", "hideForOwnTeam", "always"];
    let modify = team()
        .then(lit("displayName").then(arg("displayName", Ty::Component).run(display_name)))
        .then(lit("color").then(lit("reset").run(color)).then(arg("value", Ty::TeamColor).run(color)))
        .then(flag("friendlyFire", friendly))
        .then(flag("seeFriendlyInvisibles", friendly))
        .then(one_of("nametagVisibility", visibility, sight))
        .then(one_of("deathMessageVisibility", visibility, sight))
        .then(one_of("collisionRule", collision, ["never", "pushOwnTeam", "pushOtherTeams", "always"]))
        .then(lit("prefix").then(arg("prefix", Ty::Component).run(affix)))
        .then(lit("suffix").then(arg("suffix", Ty::Component).run(affix)));
    let command = lit("team")
        .then(lit("list").run(list_teams).then(team().run(list_members)))
        .then(lit("add").then(arg("team", Ty::Word).run(add).then(arg("displayName", Ty::Component).run(add))))
        .then(lit("remove").then(team().run(remove)))
        .then(lit("empty").then(team().run(empty)))
        .then(lit("join").then(team().run(join).then(members(join))))
        .then(lit("leave").then(members(leave)))
        .then(lit("modify").then(modify));
    let value = |k: &'static str| lit(k).then(arg("value", Ty::Int(i32::MIN, i32::MAX)).run(trigger));
    vec![
        command.level(PermissionLevel::Gamemasters),
        lit("teammsg").then(arg("message", Ty::Message).run(message)),
        lit("tm").to(To::Command("teammsg")),
        lit("trigger").then(arg("objective", Ty::Objective).run(trigger).then(value("add")).then(value("set"))),
    ]
}

// ---------------- team ----------------

/// `TeamArgument.getTeam`
fn team(c: &Ctx, a: &Args) -> Res<String> {
    let name = a.str("team")?;
    if c.cmds.scoreboard.team(name).is_none() {
        return Err(err("team.notFound", &[name]));
    }
    Ok(name.to_string())
}

/// 改这个队伍的设置，返回改完以后的 `[显示名]`；`f` 返回错误时没有改。
fn edit(c: &mut Ctx, a: &Args, f: impl FnOnce(&mut Team) -> Res<()>) -> Res<String> {
    let name = team(c, a)?;
    let Some(t) = c.cmds.scoreboard.teams.get_mut(&name) else { return Ok(name) };
    f(t)?;
    let shown = t.shown();
    c.cmds.teams_changed = true;
    Ok(shown)
}

/// 新的值和原来一样时报 `key`。
fn swap<T: PartialEq>(old: &mut T, new: T, key: &'static str) -> Res<()> {
    if *old == new {
        return Err(err(key, &[]));
    }
    *old = new;
    Ok(())
}

fn list_teams(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let names: Vec<String> = c.cmds.scoreboard.teams.values().map(Team::shown).collect();
    if names.is_empty() {
        c.success(s, "commands.team.list.teams.empty", &[]);
    } else {
        c.success(s, "commands.team.list.teams.success", &[&names.len().to_string(), &names.join(", ")]);
    }
    Ok(names.len() as i32)
}

fn list_members(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let name = team(c, a)?;
    let Some(t) = c.cmds.scoreboard.team(&name) else { return Ok(0) };
    // 列的是记分板里的名字，实体就是它的 UUID
    let (shown, members) = (t.shown(), t.members.iter().cloned().collect::<Vec<_>>());
    if members.is_empty() {
        c.success(s, "commands.team.list.members.empty", &[&shown]);
    } else {
        c.success(s, "commands.team.list.members.success", &[&shown, &members.len().to_string(), &members.join(", ")]);
    }
    Ok(members.len() as i32)
}

fn add(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let name = a.str("team")?;
    let display = match a.opt_tag("displayName") {
        Some(t) => component::resolve_line(c, s, t)?,
        None => name.to_string().into(),
    };
    if c.cmds.scoreboard.team(name).is_some() {
        return Err(err("commands.team.add.duplicate", &[]));
    }
    let t = Team { display, ..Team::default() };
    let shown = t.shown();
    c.cmds.scoreboard.teams.insert(name.to_string(), t);
    c.success(s, "commands.team.add.success", &[&shown]);
    Ok(c.cmds.scoreboard.teams.len() as i32)
}

fn remove(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let name = team(c, a)?;
    let shown = c.cmds.scoreboard.teams.remove(&name).map_or(name, |t| t.shown());
    c.cmds.teams_changed = true;
    c.success(s, "commands.team.remove.success", &[&shown]);
    Ok(c.cmds.scoreboard.teams.len() as i32)
}

fn empty(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let mut n = 0;
    let shown = edit(c, a, |t| {
        n = std::mem::take(&mut t.members).len();
        if n == 0 { Err(err("commands.team.empty.unchanged", &[])) } else { Ok(()) }
    })?;
    c.success(s, "commands.team.empty.success", &[&n.to_string(), &shown]);
    Ok(n as i32)
}

fn join(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let name = team(c, a)?;
    let members = match a.opt_holder("members") {
        Some(h) => c.holders(s, h, true)?,
        None => {
            let e = s.entity.ok_or_else(|| err("permissions.requires.entity", &[]))?;
            vec![c.cmds.scoreboard_name(c.host, e)]
        }
    };
    let mut tally = Tally::default();
    for m in members {
        let joined = c.cmds.scoreboard.join(&m, &name);
        tally.add(Who::Name(m), joined as i32);
    }
    c.cmds.teams_changed = true;
    let shown = c.cmds.scoreboard.team(&name).map_or(String::new(), Team::shown);
    let keys = ["commands.team.join.success.single", "commands.team.join.success.multiple"];
    tally.send(c, s, None, keys, |who, _| vec![who.to_string(), shown.clone()])
}

fn leave(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let members = c.holders(s, a.holder("members")?, true)?;
    let mut tally = Tally::default();
    for m in members {
        let left = c.cmds.scoreboard.leave(&m);
        tally.add(Who::Name(m), left as i32);
    }
    c.cmds.teams_changed = true;
    let keys = ["commands.team.leave.success.single", "commands.team.leave.success.multiple"];
    tally.send(c, s, None, keys, |who, _| vec![who.to_string()])
}

fn display_name(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let display = component::resolve_line(c, s, a.tag("displayName")?)?;
    let shown = edit(c, a, |t| swap(&mut t.display, display, "commands.team.option.name.unchanged"))?;
    c.success(s, "commands.team.option.name.success", &[&shown]);
    Ok(0)
}

fn color(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let new = a.opt_str("value").map(str::to_string);
    let shown = edit(c, a, |t| swap(&mut t.color, new.clone(), "commands.team.option.color.unchanged"))?;
    match new {
        Some(color) => c.success(s, "commands.team.option.color.success", &[&shown, &color]),
        None => c.success(s, "commands.team.option.color.clear.success", &[&shown]),
    }
    Ok(0)
}

fn friendly(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (on, fire) = (a.bool("allowed")?, a.has("friendlyFire"));
    let [already, done] = match (fire, on) {
        (true, true) => ["commands.team.option.friendlyfire.alreadyEnabled", "commands.team.option.friendlyfire.enabled"],
        (true, false) => ["commands.team.option.friendlyfire.alreadyDisabled", "commands.team.option.friendlyfire.disabled"],
        (false, true) => ["commands.team.option.seeFriendlyInvisibles.alreadyEnabled", "commands.team.option.seeFriendlyInvisibles.enabled"],
        (false, false) => ["commands.team.option.seeFriendlyInvisibles.alreadyDisabled", "commands.team.option.seeFriendlyInvisibles.disabled"],
    };
    let shown = edit(c, a, |t| swap(if fire { &mut t.friendly_fire } else { &mut t.see_friendly_invisibles }, on, already))?;
    c.success(s, done, &[&shown]);
    Ok(0)
}

fn visibility(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    use Visibility::*;
    let v = [Never, HideForOtherTeams, HideForOwnTeam].into_iter().find(|v| a.has(v.name())).unwrap_or(Always);
    let name = c.host.translate(&format!("team.visibility.{}", v.name()), &[]);
    if a.has("nametagVisibility") {
        let shown = edit(c, a, |t| swap(&mut t.nametag_visibility, v, "commands.team.option.nametagVisibility.unchanged"))?;
        c.success(s, "commands.team.option.nametagVisibility.success", &[&shown, &name]);
    } else {
        let shown = edit(c, a, |t| swap(&mut t.death_message_visibility, v, "commands.team.option.deathMessageVisibility.unchanged"))?;
        c.success(s, "commands.team.option.deathMessageVisibility.success", &[&shown, &name]);
    }
    Ok(0)
}

fn collision(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    use CollisionRule::*;
    let v = [Never, PushOwnTeam, PushOtherTeams].into_iter().find(|v| a.has(v.name())).unwrap_or(Always);
    let name = c.host.translate(&format!("team.collision.{}", v.name()), &[]);
    let shown = edit(c, a, |t| swap(&mut t.collision, v, "commands.team.option.collisionRule.unchanged"))?;
    c.success(s, "commands.team.option.collisionRule.success", &[&shown, &name]);
    Ok(0)
}

/// 前缀、后缀：反馈里是文字本身，和原来一样也算成功。
fn affix(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let prefix = a.has("prefix");
    let line = component::resolve_line(c, s, a.tag(if prefix { "prefix" } else { "suffix" })?)?;
    let text = line.to_string();
    edit(c, a, |t| {
        *(if prefix { &mut t.prefix } else { &mut t.suffix }) = line;
        Ok(())
    })?;
    c.success(s, if prefix { "commands.team.option.prefix.success" } else { "commands.team.option.suffix.success" }, &[&text]);
    Ok(1)
}

// ---------------- teammsg ----------------

fn message(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let from = s.entity.ok_or_else(|| err("permissions.requires.entity", &[]))?;
    let Some((name, t)) = c.cmds.team_of(from) else { return Err(err("commands.teammsg.failed.noteam", &[])) };
    let (name, shown) = (name.clone(), t.shown());
    // 收得到的：自己和同队的玩家
    let mut to: Vec<EntityId> = c.host.ids().into_iter().map(EntityId::Player).collect();
    to.retain(|e| *e == from || c.cmds.team_of(*e).is_some_and(|p| *p.0 == name));
    if to.is_empty() {
        return Ok(0);
    }
    let text = c.message_text(s, a.message("message")?)?;
    let who = s.name(c.cmds, c.host);
    for &e in &to {
        let key = if e == from { "chat.type.team.sent" } else { "chat.type.team.text" };
        let line = c.host.translate(key, &[shown.clone(), who.clone(), text.clone()]);
        c.on(e, |c| c.host.message(line, None));
    }
    Ok(to.len() as i32)
}

// ---------------- trigger ----------------

fn trigger(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let Some(me) = s.entity.filter(|e| e.is_player()) else { return Err(err("permissions.requires.player", &[])) };
    let o = objective(c, a, "objective")?;
    if c.cmds.scoreboard.objective(&o).is_none_or(|o| o.criteria != "trigger") {
        return Err(err("commands.trigger.failed.invalid", &[]));
    }
    let who = c.cmds.scoreboard_name(c.host, me);
    if !c.cmds.scoreboard.lock(&who, &o) {
        return Err(err("commands.trigger.failed.unprimed", &[]));
    }
    let old = c.cmds.scoreboard.get_or_create(&who, &o);
    let display = shown(c, &o);
    let Some(v) = a.opt_int("value") else {
        let new = old.wrapping_add(1);
        c.cmds.set_score(c.host, &who, &o, new);
        c.success(s, "commands.trigger.simple.success", &[&display]);
        return Ok(new);
    };
    let (new, key) = if a.has("add") { (old.wrapping_add(v), "commands.trigger.add.success") } else { (v, "commands.trigger.set.success") };
    c.cmds.set_score(c.host, &who, &o, new);
    c.success(s, key, &[&display, &v.to_string()]);
    Ok(new)
}
