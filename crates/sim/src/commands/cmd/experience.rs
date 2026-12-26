//! `experience`、`xp`，照抄原版 26.3 `ExperienceCommand`。经验的算法在 `sim::experience`。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::entity::EntityId;
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};

pub fn nodes() -> [Node; 2] {
    let one = |name| {
        let change = |verb, min, run: fn(&mut Ctx, &Source, &Args) -> Res<i32>| {
            let amount = arg("amount", Ty::Int(min, i32::MAX)).run(run).then(lit("points").run(run)).then(lit("levels").run(run));
            lit(verb).then(arg("target", Ty::PLAYERS).then(amount))
        };
        let query = lit("query").then(arg("target", Ty::PLAYER).then(lit("points").run(query)).then(lit("levels").run(query)));
        lit(name).then(change("add", i32::MIN, add)).then(change("set", 0, set)).then(query)
    };
    [one("experience"), one("xp")]
}

/// 反馈，返回改了几个玩家（只有一个）。keys = 点数、级数的语言键。
fn done(c: &mut Ctx, s: &Source, a: &Args, keys: [&'static str; 2]) -> Res<i32> {
    let who = c.name(EntityId::Player);
    c.success(s, keys[a.has("levels") as usize], &[&a.int("amount")?.to_string(), &who]);
    Ok(1)
}

fn add(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("target")?)?;
    let (n, p) = (a.int("amount")?, c.host.player_mut());
    if a.has("levels") {
        p.give_xp_levels(n);
    } else {
        p.give_xp(n);
    }
    done(c, s, a, ["commands.experience.add.points.success.single", "commands.experience.add.levels.success.single"])
}

fn set(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("target")?)?;
    let (n, p) = (a.int("amount")?, c.host.player_mut());
    if a.has("levels") {
        p.xp.level = n;
    } else if !p.set_xp(n) {
        return Err(err("commands.experience.set.points.invalid", &[]));
    }
    done(c, s, a, ["commands.experience.set.points.success.single", "commands.experience.set.levels.success.single"])
}

fn query(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("target")?)?;
    let x = &c.host.player().xp;
    let n = if a.has("levels") { x.level } else { x.points() };
    let who = c.name(EntityId::Player);
    c.success(s, if a.has("levels") { "commands.experience.query.levels" } else { "commands.experience.query.points" }, &[&who, &n.to_string()]);
    Ok(n)
}
